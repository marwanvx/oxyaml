// Differential fuzz: mutate corpus files, compare Rust CST dump with eemeli's (and check Rust never crashes).
// Usage: node fuzz.mjs [iterations=20000] [seed=1] [tmpdir]
import { spawnSync } from 'node:child_process';
import { readdirSync, statSync, readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { dumpCst } from './cst-dump.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
const bin = path.join(here, 'target/release/cst');
const N = Number(process.argv[2] ?? 20000);
let seed = Number(process.argv[3] ?? 1);
const tmp = process.argv[4] ?? '/tmp/oxyaml-fuzz';
mkdirSync(tmp, { recursive: true });
const rnd = () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 2 ** 32);
const ri = n => Math.floor(rnd() * n);

const files = [];
(function walk(p) {
  const st = statSync(p);
  if (st.isDirectory()) for (const e of readdirSync(p)) walk(path.join(p, e));
  else if (/\.ya?ml$/.test(p) && st.size < 6000) files.push(p);
})(path.join(root, 'tools/corpus'));
files.sort();

const frags = ['- ', '? ', ': ', ':', '-', '{', '}', '[', ']', ',', '"', "'", '|', '>', '|2', '>-', '|+', '&a ', '*a', '!t ', '!!str ', '%YAML 1.2\n', '---', '...', '#', ' #c', '\t', '  ', '\n', '\r\n', '\r', 'é', '\u{1F600}', '﻿', '\\', '\\"', "''", '? a\n: b\n', '[a, b]', '{a: 1}'];
function mutate(s) {
  const k = 1 + ri(4);
  for (let i = 0; i < k; i++) {
    const m = ri(8);
    const lines = s.split('\n');
    if (m === 0) lines.splice(ri(lines.length), 1);
    else if (m === 1) { const j = ri(lines.length); lines.splice(j, 0, lines[j]); }
    else if (m === 2) { const j = ri(lines.length); lines[j] = ' '.repeat(ri(5)) + lines[j].trimStart(); }
    else if (m === 3) { const j = ri(lines.length); lines[j] = '\t' + lines[j]; }
    else if (m === 4) { s = lines.join('\n'); s = s.slice(0, ri(s.length + 1)); continue; }
    else { // insert fragment at random char position
      s = lines.join('\n'); const p = ri(s.length + 1); s = s.slice(0, p) + frags[ri(frags.length)] + s.slice(p); continue; }
    s = lines.join('\n');
  }
  return s;
}
function canon(v) {
  if (Array.isArray(v)) return '[' + v.map(canon).join(',') + ']';
  if (v && typeof v === 'object') return '{' + Object.keys(v).sort().map(k => JSON.stringify(k) + ':' + canon(v[k])).join(',') + '}';
  return JSON.stringify(v);
}
let same = 0, diff = 0, crash = 0;
const bad = [];
const B = 500;
for (let i = 0; i < N; i += B) {
  const names = [], texts = [];
  for (let j = 0; j < Math.min(B, N - i); j++) {
    const src = readFileSync(files[ri(files.length)], 'utf8');
    const t = mutate(src);
    const f = path.join(tmp, 'f' + j + '.yaml');
    writeFileSync(f, t);
    names.push(f); texts.push(t);
  }
  const r = spawnSync(bin, ['dump', ...names], { maxBuffer: 4 << 30, encoding: 'utf8' });
  if (r.status !== 0) { crash++; bad.push({ why: 'crash batch ' + i, err: r.stderr.slice(0, 300) }); continue; }
  const lines = r.stdout.split('\n');
  names.forEach((f, j) => {
    const text = readFileSync(f).toString('utf8');
    let js; try { js = dumpCst(text); } catch (e) { return; }
    if (canon(js) === canon(JSON.parse(lines[j]))) same++;
    else { diff++; if (bad.length < 20) { const keep = path.join(tmp, 'bad' + bad.length + '.yaml'); writeFileSync(keep, text); bad.push({ file: keep }); } }
  });
}
console.log(JSON.stringify({ iterations: N, identical: same, different: diff, crashedBatches: crash }));
for (const b of bad) console.log(JSON.stringify(b));
