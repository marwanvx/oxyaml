#!/usr/bin/env node
// Parity harness: sends the same LSP requests to the oracle (yls) and a candidate and diffs the results.
//   node tools/parity/run.mjs [--set smoke|broken|unicode|full|all] [--category <name>...]
//        (--record | --replay | --live) [--check] [-- <server command...>]
// See tools/parity/README.md.
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { LspClient, defaultSettings } from '../lsp/client.mjs';
import { vscodeCapabilities } from '../lsp/capabilities.mjs';
import { normalize } from './normalize.mjs';
import { applyDifferences } from './differences.mjs';
import { diff, formatDiff } from './diff.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, '../..');
const corpusRoot = path.join(repoRoot, 'tools/corpus');
const recordedDir = path.join(here, 'recorded');
const outDir = path.join(here, 'out');
const oraclePkg = path.join(repoRoot, 'tools/oracle/node_modules/yaml-language-server');
const ORACLE_CMD = ['node', path.join(oraclePkg, 'bin/yaml-language-server'), '--stdio'];
const SETS = ['smoke', 'broken', 'unicode', 'full', 'all'];

function usage(msg) {
  if (msg) console.error('error: ' + msg);
  console.error('usage: node tools/parity/run.mjs [--set ' + SETS.join('|') + '] [--category <name>...] (--record | --replay | --live) [--check] [-- <server command...>]');
  process.exit(2);
}

// ---- arguments
const argv = process.argv.slice(2);
const sepAt = argv.indexOf('--');
const flags = sepAt < 0 ? argv : argv.slice(0, sepAt);
const serverCmd = sepAt < 0 ? [] : argv.slice(sepAt + 1);
const opts = { set: 'smoke', categories: [], mode: null, check: false };
for (let i = 0; i < flags.length; i++) {
  const f = flags[i];
  if (f === '--set') opts.set = flags[++i];
  else if (f === '--category') opts.categories.push(flags[++i]);
  else if (f === '--record' || f === '--replay' || f === '--live') {
    if (opts.mode) usage('only one of --record, --replay, --live');
    opts.mode = f.slice(2);
  } else if (f === '--check') opts.check = true;
  else usage('unknown argument ' + f);
}
if (!opts.mode) usage('one of --record, --replay, --live is required');
if (!SETS.includes(opts.set)) usage('unknown --set ' + opts.set);
if (opts.mode !== 'record' && !serverCmd.length) usage('--' + opts.mode + ' needs a server command after --');

// ---- categories
const catDir = path.join(here, 'categories');
const allCats = [];
for (const f of fs.readdirSync(catDir).filter((f) => f.endsWith('.mjs')).sort()) {
  allCats.push((await import(pathToFileURL(path.join(catDir, f)).href)).default);
}
for (const n of opts.categories) if (!allCats.some((c) => c.name === n)) usage('unknown category ' + n + ' (have: ' + allCats.map((c) => c.name).join(', ') + ')');
const categories = allCats.filter((c) => !opts.categories.length || opts.categories.includes(c.name));

// ---- input sets
function walk(dir) {
  if (!fs.existsSync(dir)) return [];
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = path.join(dir, e.name);
    return e.isDirectory() ? walk(p) : [p];
  });
}
function selectFiles(set) {
  const roots = { smoke: ['smoke'], broken: ['broken'], unicode: ['unicode'], full: ['data'], all: ['smoke', 'broken', 'unicode'] }[set];
  const files = roots.flatMap((r) => walk(path.join(corpusRoot, r)))
    .filter((p) => /\.ya?ml$/.test(p) && !(set === 'full' && path.basename(p) === 'out.yaml'))
    .map((p) => path.relative(corpusRoot, p).split(path.sep).join('/'));
  if (set === 'full' && !files.length) usage('tools/corpus/data is empty; run cargo xtask corpus first');
  return files.sort();
}
const files = selectFiles(opts.set);
function corpusHash() {
  const h = crypto.createHash('sha256');
  for (const rel of [...files, 'manifest.txt'].sort()) {
    h.update(rel + '\0');
    h.update(fs.readFileSync(path.join(corpusRoot, rel)));
    h.update('\0');
  }
  return h.digest('hex');
}
const oracleVersion = JSON.parse(fs.readFileSync(path.join(oraclePkg, 'package.json'), 'utf8')).version;

// ---- running one server over all categories
const settings = defaultSettings();
const initializationOptions = { handledSchemaProtocols: ['file'] };
const normCtx = { corpusRoot, repoRoot };

async function runServer(command, label) {
  const results = {}; // category -> { inputKey: normalized result }
  for (const cat of categories) {
    const ctx = { spawn: () => new LspClient(command, { settings, sampleRss: false }), settings, initializationOptions, corpusRoot };
    const inputs = cat.perFile ? files : cat.inputs;
    results[cat.name] = {};
    try {
      if (cat.perFile) {
        ctx.client = ctx.spawn();
        await ctx.client.request('initialize', { processId: process.pid, rootUri: null, capabilities: vscodeCapabilities(), initializationOptions });
        ctx.client.notify('initialized', {});
        ctx.client.notify('workspace/didChangeConfiguration', { settings });
      }
      for (const key of inputs) {
        let input = key;
        if (cat.perFile) {
          const abs = path.join(corpusRoot, key);
          input = { rel: key, path: abs, uri: pathToFileURL(abs).href, text: fs.readFileSync(abs, 'utf8') };
        }
        try {
          results[cat.name][key] = normalize(await cat.run(ctx, input), normCtx);
        } catch (e) {
          results[cat.name][key] = { harnessError: String(e.message ?? e) };
          console.error(label + ' ' + cat.name + '/' + key + ': ' + (e.message ?? e));
        }
      }
    } finally {
      ctx.client?.kill();
    }
  }
  return results;
}

// ---- recordings
const recFile = (cat, key) => path.join(recordedDir, cat.name, key + '.json');
const writeJson = (p, v) => { fs.mkdirSync(path.dirname(p), { recursive: true }); fs.writeFileSync(p, JSON.stringify(v, null, 2) + '\n'); };

function record(results) {
  let n = 0;
  for (const cat of categories) {
    for (const [key, res] of Object.entries(results[cat.name])) {
      if (res?.harnessError) throw new Error('oracle failed on ' + cat.name + '/' + key + ': ' + res.harnessError);
      writeJson(recFile(cat, key), res);
      n++;
    }
  }
  writeJson(path.join(recordedDir, 'meta.json'), { oracleVersion, corpusHash: corpusHash(), set: opts.set });
  console.log('recorded ' + n + ' results to ' + path.relative(repoRoot, recordedDir) + ' (oracle ' + oracleVersion + ', set ' + opts.set + ')');
}

function loadRecorded() {
  const metaPath = path.join(recordedDir, 'meta.json');
  if (!fs.existsSync(metaPath)) usage('no recordings: run with --record first');
  const meta = JSON.parse(fs.readFileSync(metaPath, 'utf8'));
  if (meta.oracleVersion !== oracleVersion) {
    console.error('error: recordings are from yaml-language-server ' + meta.oracleVersion + ' but the pinned oracle is ' + oracleVersion + '. Re-record with --record.');
    process.exit(2);
  }
  if (meta.set === opts.set && meta.corpusHash !== corpusHash()) {
    console.error('warning: the corpus changed since recording (hash differs); re-record for exact results.');
  }
  const out = {};
  for (const cat of categories) {
    out[cat.name] = {};
    for (const key of cat.perFile ? files : cat.inputs) {
      const p = recFile(cat, key);
      if (fs.existsSync(p)) out[cat.name][key] = JSON.parse(fs.readFileSync(p, 'utf8'));
    }
  }
  return out;
}

// ---- comparison and report
function compare(oracle, candidate) {
  const summary = [];
  for (const cat of categories) {
    const mismatches = [];
    const keys = Object.keys(candidate[cat.name]);
    for (const key of keys) {
      const o = oracle[cat.name][key];
      const c = candidate[cat.name][key];
      if (o === undefined) { mismatches.push({ key, diff: [], note: 'no oracle result' }); continue; }
      const { oracle: no, candidate: nc, applied } = applyDifferences(o, c, { category: cat.name, input: key });
      const d = diff(no, nc);
      if (d.length) mismatches.push({ key, diff: d, applied });
    }
    summary.push({ category: cat.name, total: keys.length, passed: keys.length - mismatches.length, mismatches });
  }
  return summary;
}

function report(summary, header) {
  const lines = [];
  let md = '# Parity report\n\n' + header + '\n\n| category | passed | total | % |\n|---|---|---|---|\n';
  for (const s of summary) {
    const pct = s.total ? ((100 * s.passed) / s.total).toFixed(1) : '0.0';
    const line = s.category + ': ' + s.passed + '/' + s.total + ' = ' + pct + '%';
    console.log(line);
    lines.push(line);
    md += '| ' + s.category + ' | ' + s.passed + ' | ' + s.total + ' | ' + pct + ' |\n';
  }
  for (const s of summary) {
    for (const m of s.mismatches) {
      md += '\n## ' + s.category + ' / ' + m.key + '\n\n' + (m.note ? m.note + '\n' : '') + '```\n' + formatDiff(m.diff) + '\n```\n';
    }
  }
  fs.mkdirSync(outDir, { recursive: true });
  fs.writeFileSync(path.join(outDir, 'report.md'), md);
  const bad = summary.reduce((n, s) => n + s.mismatches.length, 0);
  if (bad) console.log(bad + ' mismatch(es); details in ' + path.relative(repoRoot, path.join(outDir, 'report.md')));
  return bad;
}

// Hook for task 4.3: compare against tools/parity/baseline.json and fail on regressions.
// For now --check fails on any mismatch.
function checkAgainstBaseline(summary) {
  return summary.every((s) => s.mismatches.length === 0);
}

// ---- main
if (opts.mode === 'record') {
  record(await runServer(serverCmd.length ? serverCmd : ORACLE_CMD, 'oracle'));
  process.exit(0);
}
const candidate = await runServer(serverCmd, 'candidate');
const oracle = opts.mode === 'replay' ? loadRecorded() : await runServer(ORACLE_CMD, 'oracle');
const summary = compare(oracle, candidate);
report(summary, 'mode: ' + opts.mode + ', set: ' + opts.set + ', oracle: yaml-language-server ' + oracleVersion + ', candidate: `' + serverCmd.join(' ') + '`');
process.exit(opts.check && !checkAgainstBaseline(summary) ? 1 : 0);
