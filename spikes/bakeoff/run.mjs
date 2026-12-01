// Runs every candidate over lists/*.txt, compares with ref.jsonl, writes metrics.json and cand/<name>.jsonl.
import { readFileSync, writeFileSync, existsSync, mkdirSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '../..');
const L = n => readFileSync(join(here, 'lists', n + '.txt'), 'utf8').split('\n').filter(Boolean);
const lists = { broken: L('broken'), suite: L('suite'), corpus: L('corpus') };
const all = [...lists.broken, ...lists.suite, ...lists.corpus];
const ref = new Map(readFileSync(join(here, 'ref.jsonl'), 'utf8').split('\n').filter(Boolean).map(l => { const o = JSON.parse(l); return [o.file, o.errors]; }));
const big = join(root, 'tools/bench/results/big.yaml'), small = join(root, 'tools/bench/results/small.yaml');
const cands = { yaml_parser: 'yp', 'saphyr-parser': 'sa', 'rlsp-yaml-parser': 'rl', biome_yaml_parser: 'bi' };
mkdirSync(join(here, 'cand'), { recursive: true });
const pct = (a, b) => b ? +(100 * a / b).toFixed(1) : 0;
const suiteBad = f => existsSync(join(dirname(f), 'error'));

function score(get) {
  const m = {};
  const brk = lists.broken;
  let fl = 0, vd = 0;
  for (const f of brk) { const o = ref.get(f), c = get(f); const ov = o.length > 0, cv = c.length > 0; if (ov === cv) { vd++; if (!ov || o[0].line === c[0].line) fl++; } }
  m.broken = { n: brk.length, firstLine: fl, verdict: vd };
  let sv = 0, sbad = 0; const sfail = [];
  for (const f of lists.suite) { const c = get(f).length > 0; if (c === suiteBad(f)) sv++; else sfail.push(f); }
  m.suite = { n: lists.suite.length, verdict: sv, pct: pct(sv, lists.suite.length), invalidFiles: lists.suite.filter(suiteBad).length, fail: sfail.map(f => f.split('yaml-test-suite/')[1]) };
  let cv = 0, cl = 0, fe = 0, me = 0; const fes = [], mes = [], lineDiff = [];
  for (const f of lists.corpus) { const o = ref.get(f), c = get(f); const ov = o.length > 0, cc = c.length > 0; if (ov === cc) { cv++; if (!ov || o[0].line === c[0].line) cl++; else lineDiff.push(f); } else if (cc) { fe++; fes.push(f); } else { me++; mes.push(f); } }
  m.corpus = { n: lists.corpus.length, verdict: cv, verdictPct: pct(cv, lists.corpus.length), firstLine: cl, firstLinePct: pct(cl, lists.corpus.length), falseErrors: fe, missedErrors: me, oracleErrFiles: lists.corpus.filter(f => ref.get(f).length).length, falseExamples: fes.slice(0, 5), missedExamples: mes.slice(0, 5) };
  return m;
}

const metrics = { eemeli: {} };
// eemeli's own suite score + speed
metrics.eemeli = score(f => ref.get(f) || []);
metrics.eemeli.bigMs = +spawnSync('node', [join(here, 'ref.mjs'), '--bench', big, '10'], { encoding: 'utf8' }).stdout;
metrics.eemeli.smallMs = +spawnSync('node', [join(here, 'ref.mjs'), '--bench', small, '10'], { encoding: 'utf8' }).stdout;
const t = spawnSync('/usr/bin/time', ['-v', 'node', join(here, 'ref.mjs'), '--bench', big, '1'], { encoding: 'utf8' });
metrics.eemeli.rssMB = +(+/Maximum resident set size \(kbytes\): (\d+)/.exec(t.stderr)[1] / 1024).toFixed(1);

for (const [name, tag] of Object.entries(cands)) {
  const bin = join(here, 'target', tag, 'release/bakeoff');
  const res = new Map(); const crashed = [];
  const runChunk = fs => spawnSync(bin, fs, { encoding: 'utf8', maxBuffer: 1 << 28, timeout: 120000 });
  for (let i = 0; i < all.length; i += 200) {
    const chunk = all.slice(i, i + 200);
    const r = runChunk(chunk);
    let lines = r.stdout.split('\n').filter(Boolean).map(l => JSON.parse(l));
    if (r.status !== 0 || lines.length !== chunk.length) {
      const got = new Set(lines.map(o => o.file));
      for (const f of chunk) if (!got.has(f)) {
        const r1 = runChunk([f]);
        if (r1.status === 0 && r1.stdout.trim()) lines.push(JSON.parse(r1.stdout.trim())); else { crashed.push(f); lines.push({ file: f, errors: [{ line: 0, col: 0, message: 'CRASH/TIMEOUT' }] }); }
      }
    }
    for (const o of lines) res.set(o.file, o);
  }
  const panics = [...res.values()].filter(o => o.panic).map(o => o.file);
  writeFileSync(join(here, 'cand', name + '.jsonl'), all.map(f => JSON.stringify(res.get(f))).join('\n') + '\n');
  const m = score(f => res.get(f)?.errors || []);
  m.crashed = crashed.map(f => f.replace(root + '/', '')); m.panics = panics.map(f => f.replace(root + '/', ''));
  const bench = f => +spawnSync(bin, ['--bench', f, '10'], { encoding: 'utf8' }).stdout;
  m.bigMs = bench(big); m.smallMs = bench(small);
  const tt = spawnSync('/usr/bin/time', ['-v', bin, '--bench', big, '1'], { encoding: 'utf8' });
  m.rssMB = +(+/Maximum resident set size \(kbytes\): (\d+)/.exec(tt.stderr)[1] / 1024).toFixed(1);
  const ll = spawnSync(bin, ['--lossless', ...lists.corpus.filter(f => !ref.get(f).length).slice(0, 400)], { encoding: 'utf8', maxBuffer: 1 << 28 });
  const lls = ll.stdout.split('\n').filter(Boolean).map(l => JSON.parse(l));
  m.lossless = lls.length && lls[0].lossless !== null ? { checked: lls.length, ok: lls.filter(o => o.lossless === true).length } : null;
  metrics[name] = m;
  console.error('done', name);
}
writeFileSync(join(here, 'metrics.json'), JSON.stringify(metrics, null, 1));
