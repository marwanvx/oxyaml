#!/usr/bin/env node
// Compares oxyaml_syntax's output with the oracle library's (eemeli/yaml, pinned in tools/oracle) over the corpus.
//   node tools/syntax-diff/compare.mjs --mode cst [--set smoke|broken|unicode|yls|full|all] [--fuzz N [--seed S]]
//        [--files F...] [--no-build]
// See tools/syntax-diff/README.md.
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { SETS, corpusRoot, selectFiles } from '../corpus/sets.mjs';
import { canon, firstDiff, repoRoot } from './lib.mjs';
import { makeFuzzer } from './fuzz.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const outDir = path.join(here, 'out');
const modes = fs.readdirSync(path.join(here, 'modes')).filter((f) => f.endsWith('.mjs')).map((f) => f.slice(0, -4)).sort();
const BATCH = 200;

function usage(msg) {
  if (msg) console.error('error: ' + msg);
  console.error('usage: node tools/syntax-diff/compare.mjs --mode ' + modes.join('|') + ' [--set ' + SETS.join('|') + '] [--fuzz N [--seed S]] [--files F...] [--no-build] [--version 1.1|1.2] [--custom-tags [JSON]]');
  process.exit(2);
}

const argv = process.argv.slice(2);
const DEFAULT_CUSTOM_TAGS = "[\"!Ref scalar\", \"!GetAtt sequence\", \"!Sub scalar:string\", \"!If sequence:array\", \"!Map mapping:object\", \"!Bad\", \"!Num scalar:number\", \"!X foo\"]";
const opts = { mode: null, set: 'full', fuzz: 0, seed: 1, files: [], build: true, version: '1.2', customTags: [] };
for (let i = 0; i < argv.length; i++) {
  const f = argv[i];
  if (f === '--mode') opts.mode = argv[++i];
  else if (f === '--set') opts.set = argv[++i];
  else if (f === '--fuzz') opts.fuzz = Number(argv[++i]);
  else if (f === '--seed') opts.seed = Number(argv[++i]);
  else if (f === '--no-build') opts.build = false;
  else if (f === '--version') opts.version = argv[++i];
  else if (f === '--custom-tags') {
    // a JSON array of yaml.customTags strings; without a value, a representative list (see the README)
    const v = argv[i + 1] && !argv[i + 1].startsWith('--') ? argv[++i] : DEFAULT_CUSTOM_TAGS;
    try { opts.customTags = JSON.parse(v); } catch { usage('--custom-tags needs a JSON array of strings'); }
    if (!Array.isArray(opts.customTags) || !opts.customTags.every((t) => typeof t === 'string')) usage('--custom-tags needs a JSON array of strings');
  }
  else if (f === '--files') { while (argv[i + 1] && !argv[i + 1].startsWith('--')) opts.files.push(argv[++i]); }
  else usage('unknown argument ' + f);
}
if (!['1.1', '1.2'].includes(opts.version)) usage('--version is 1.1 or 1.2');
if (!modes.includes(opts.mode)) usage('--mode is required (have: ' + modes.join(', ') + ')');
if (!SETS.includes(opts.set)) usage('unknown --set ' + opts.set);
if (!Number.isInteger(opts.fuzz) || opts.fuzz < 0 || !Number.isFinite(opts.seed)) usage('--fuzz and --seed must be numbers');
if (!fs.existsSync(path.join(repoRoot, 'tools/oracle/node_modules/yaml'))) usage('the oracle is not installed; run npm ci --prefix tools/oracle');
const mode = await import(pathToFileURL(path.join(here, 'modes', opts.mode + '.mjs')).href);
// modes that parse with yls's options (doc) take the same version and custom tags on both sides
mode.configure?.({ version: opts.version, customTags: opts.customTags });
if ((opts.version !== '1.2' || opts.customTags.length) && !mode.configure) usage('--version and --custom-tags apply to mode doc only');

// ---- the oxyaml side: a cargo example of oxyaml_syntax printing one JSON line per file
if (opts.build) {
  const b = spawnSync('cargo', ['build', '--release', '-q', '-p', 'oxyaml_syntax', '--example', mode.example], { cwd: repoRoot, stdio: 'inherit' });
  if (b.status !== 0) { console.error('error: cargo build failed'); process.exit(2); }
}
const bin = path.join(process.env.CARGO_TARGET_DIR ?? path.join(repoRoot, 'target'), 'release/examples', mode.example);
if (!fs.existsSync(bin)) usage(bin + ' does not exist; build it with cargo build --release -p oxyaml_syntax --example ' + mode.example);

function runRust(paths) {
  return spawnSync(bin, [...mode.args, ...paths], { maxBuffer: 4 << 30, encoding: 'utf8' });
}

/** Compares a batch of files; returns [{ file, why }] for each mismatch or crash. */
function compareBatch(paths, counts) {
  const bad = [];
  let r = runRust(paths);
  let lines;
  if (r.status === 0) lines = r.stdout.split('\n');
  else {
    // a crash somewhere in the batch: find the culprit(s) one by one
    lines = paths.map((p) => {
      const q = runRust([p]);
      if (q.status === 0) return q.stdout.split('\n')[0];
      counts.crash++;
      bad.push({ file: p, why: 'CRASH status=' + q.status + ' signal=' + q.signal + ' ' + (q.stderr ?? '').slice(0, 300) });
      return undefined;
    });
  }
  paths.forEach((p, j) => {
    if (lines[j] === undefined) return;
    let expected;
    try { expected = mode.oracle(fs.readFileSync(p).toString('utf8')); } catch { counts.oracleThrew++; return; }
    let got;
    try { got = JSON.parse(lines[j]); } catch { counts.diff++; bad.push({ file: p, why: 'oxyaml printed invalid JSON' }); return; }
    if (canon(expected) === canon(got)) counts.equal++;
    else { counts.diff++; bad.push({ file: p, why: firstDiff(expected, got) }); }
  });
  return bad;
}

// ---- inputs
let rel = opts.files.length ? opts.files : selectFiles(opts.set);
if (opts.set === 'full' && !opts.files.length && !rel.length) usage('tools/corpus/data is empty; run cargo xtask corpus first');
let paths = rel.map((f) => path.resolve(opts.files.length ? process.cwd() : corpusRoot, f));
if (opts.fuzz) {
  const next = makeFuzzer(opts.files.length ? rel.map((f) => path.relative(corpusRoot, path.resolve(f))) : rel, opts.seed);
  const tmp = path.join(outDir, 'fuzz');
  fs.rmSync(tmp, { recursive: true, force: true });
  fs.mkdirSync(tmp, { recursive: true });
  paths = Array.from({ length: opts.fuzz }, (_, i) => {
    const p = path.join(tmp, 'f' + i + '.yaml');
    fs.writeFileSync(p, next());
    return p;
  });
}

// ---- run
const counts = { equal: 0, diff: 0, crash: 0, oracleThrew: 0 };
const bad = [];
for (let i = 0; i < paths.length; i += BATCH) bad.push(...compareBatch(paths.slice(i, i + BATCH), counts));
const total = counts.equal + counts.diff + counts.crash;
const pct = total ? ((100 * counts.equal) / total).toFixed(2) : '100.00';
console.log(mode.name + ': ' + counts.equal + '/' + total + ' = ' + pct + '%'
  + (opts.version !== '1.2' ? ' [version ' + opts.version + ']' : '') + (opts.customTags.length ? ' [' + opts.customTags.length + ' custom tags]' : '')
  + (opts.fuzz ? ' (fuzz ' + opts.fuzz + ', seed ' + opts.seed + ')' : ' (set ' + (opts.files.length ? 'files' : opts.set) + ')')
  + (counts.crash ? ', ' + counts.crash + ' crashes' : '') + (counts.oracleThrew ? ', ' + counts.oracleThrew + ' skipped (oracle threw)' : ''));
fs.mkdirSync(outDir, { recursive: true });
const report = path.join(outDir, mode.name + (opts.fuzz ? '-fuzz' : '') + '-mismatches.json');
if (bad.length) {
  fs.writeFileSync(report, JSON.stringify(bad.map((m) => ({ ...m, file: path.relative(repoRoot, m.file) })), null, 1));
  for (const m of bad.slice(0, 25)) console.log(path.relative(repoRoot, m.file) + ' :: ' + m.why);
  console.log(bad.length + ' mismatches written to ' + path.relative(repoRoot, report));
  process.exit(1);
}
fs.rmSync(report, { force: true });
