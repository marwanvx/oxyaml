// Compares the Rust CST dump with eemeli's over the corpus.
// Usage: node compare.mjs [--list] [--max N] [files or dirs...]   (default: whole corpus)
import { spawnSync } from 'node:child_process';
import { readdirSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { dumpCst, readText } from './cst-dump.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
const bin = path.join(here, 'target/release/cst');

function walk(p, out) {
  const st = statSync(p);
  if (st.isDirectory()) for (const e of readdirSync(p).sort()) walk(path.join(p, e), out);
  else if (/\.ya?ml$/.test(p)) out.push(p);
}
const args = process.argv.slice(2);
const listAll = args.includes('--list');
const mi = args.indexOf('--max');
const max = mi >= 0 ? Number(args[mi + 1]) : Infinity;
const inputs = args.filter((a, i) => !a.startsWith('--') && !(mi >= 0 && i === mi + 1));
const targets = inputs.length
  ? inputs
  : ['tools/corpus/data', 'tools/corpus/broken', 'tools/corpus/unicode'].map(d => path.join(root, d));
const files = [];
for (const t of targets) walk(t, files);
files.splice(max);

function canon(v) {
  if (Array.isArray(v)) return '[' + v.map(canon).join(',') + ']';
  if (v && typeof v === 'object')
    return '{' + Object.keys(v).sort().map(k => JSON.stringify(k) + ':' + canon(v[k])).join(',') + '}';
  return JSON.stringify(v);
}
function firstDiff(a, b, p = '$') {
  if (typeof a !== typeof b || Array.isArray(a) !== Array.isArray(b) || (a === null) !== (b === null))
    return p + ' js=' + JSON.stringify(a)?.slice(0, 80) + ' rs=' + JSON.stringify(b)?.slice(0, 80);
  if (a && typeof a === 'object') {
    const ks = [...new Set([...Object.keys(a), ...Object.keys(b)])];
    for (const k of ks) {
      if (!(k in a)) return p + '.' + k + ' only in rs';
      if (!(k in b)) return p + '.' + k + ' only in js';
      const d = firstDiff(a[k], b[k], p + (Array.isArray(a) ? '[' + k + ']' : '.' + k));
      if (d) return d;
    }
    return null;
  }
  return a === b ? null : p + ' js=' + JSON.stringify(a)?.slice(0, 80) + ' rs=' + JSON.stringify(b)?.slice(0, 80);
}

let same = 0, diff = 0, rsFail = 0, jsFail = 0;
const mism = [];
const groups = {};
const B = 100;
for (let i = 0; i < files.length; i += B) {
  const batch = files.slice(i, i + B);
  const r = spawnSync(bin, ['dump', ...batch], { maxBuffer: 4 << 30, encoding: 'utf8' });
  const lines = r.stdout.split('\n');
  if (r.status !== 0) {
    console.error('rust process failed on batch', i, r.status, r.signal, r.stderr.slice(0, 500));
    // fall back to one by one to find the culprit
    for (const f of batch) {
      const q = spawnSync(bin, ['dump', f], { maxBuffer: 4 << 30, encoding: 'utf8' });
      if (q.status !== 0) { rsFail++; mism.push({ file: f, why: 'RUST CRASH ' + q.status + ' ' + q.stderr.slice(0, 200) }); }
    }
    continue;
  }
  batch.forEach((f, j) => {
    let js;
    try { js = dumpCst(readText(f)); } catch (e) { jsFail++; return; }
    let rs;
    try { rs = JSON.parse(lines[j]); } catch (e) { rsFail++; mism.push({ file: f, why: 'bad rust json' }); return; }
    if (canon(js) === canon(rs)) same++;
    else {
      diff++;
      mism.push({ file: f, why: firstDiff(js, rs) });
    }
  });
}
const total = same + diff + rsFail;
console.log(JSON.stringify({ files: files.length, identical: same, different: diff, rustFail: rsFail, jsThrew: jsFail, pct: +(100 * same / total).toFixed(2) }));
writeFileSync(path.join(here, 'mismatches.json'), JSON.stringify(mism, null, 1));
for (const m of mism.slice(0, listAll ? 1e9 : 25)) console.log(path.relative(root, m.file), '::', m.why);
