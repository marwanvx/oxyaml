#!/usr/bin/env node
// Parity harness: sends the same LSP requests to the oracle (yls) and a candidate and diffs the results.
//   node tools/parity/run.mjs [--set smoke|broken|unicode|yls|full|all] [--category <name>...]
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
import { SETS, selectFiles } from '../corpus/sets.mjs';
import { spawnSync } from 'node:child_process';

// Selection ranges of an alias cycle nest thousands of levels (`&a [ 1, *a ]`: 3 MB of JSON) and the recursive normalize
// overflows Node's default ~1 MB JS stack on some machines, so the harness re-runs itself with 4 MB (Linux/macOS main
// threads have 8 MB). shortcut: Windows keeps the default (1 MB thread stack), make normalize iterative if it must run there.
if (process.platform !== 'win32' && !process.execArgv.some((a) => a.startsWith('--stack-size'))) {
  const r = spawnSync(process.execPath, ['--stack-size=4000', ...process.execArgv, ...process.argv.slice(1)], { stdio: 'inherit' });
  process.exit(r.status ?? 1);
}

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, '../..');
const corpusRoot = path.join(repoRoot, 'tools/corpus');
const recordedDir = path.join(here, 'recorded');
const outDir = path.join(here, 'out');
const oraclePkg = path.join(repoRoot, 'tools/oracle/node_modules/yaml-language-server');
const ORACLE_CMD = ['node', path.join(oraclePkg, 'bin/yaml-language-server'), '--stdio'];

function usage(msg) {
  if (msg) console.error('error: ' + msg);
  console.error('usage: node tools/parity/run.mjs [--set ' + SETS.join('|') + '] [--category <name>...] (--record | --replay | --live) [--check] [--write-baseline] [-- <server command...>]\n       node tools/parity/run.mjs --self-test');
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
  else if (f === '--sample') opts.sample = Number(flags[++i]);
  else if (f === '--write-baseline') opts.writeBaseline = true;
  else if (f === '--self-test') { opts.selfTest = true; opts.set = 'all'; }
  else usage('unknown argument ' + f);
}
if (!opts.mode && !opts.selfTest) usage('one of --record, --replay, --live is required');
if (opts.sample && (opts.mode === 'record' || opts.writeBaseline)) usage('--sample is for timing runs only; not with --record or --write-baseline');
if (opts.writeBaseline && opts.mode !== 'replay') usage('--write-baseline needs --replay');
if (!SETS.includes(opts.set)) usage('unknown --set ' + opts.set);
if (opts.mode !== 'record' && !opts.selfTest && !serverCmd.length) usage('--' + opts.mode + ' needs a server command after --');

// ---- categories
const catDir = path.join(here, 'categories');
const allCats = [];
for (const f of fs.readdirSync(catDir).filter((f) => f.endsWith('.mjs')).sort()) {
  allCats.push((await import(pathToFileURL(path.join(catDir, f)).href)).default);
}
for (const n of opts.categories) if (!allCats.some((c) => c.name === n)) usage('unknown category ' + n + ' (have: ' + allCats.map((c) => c.name).join(', ') + ')');
const categories = allCats.filter((c) => !opts.categories.length || opts.categories.includes(c.name));

// ---- input sets
function selectFilesChecked(set) {
  const files = selectFiles(set);
  if (set === 'full' && !files.length) usage('tools/corpus/data is empty; run cargo xtask corpus first');
  return files;
}
let files = selectFilesChecked(opts.set);
function corpusHash() {
  const h = crypto.createHash('sha256');
  for (const rel of [...files, 'manifest.txt'].sort()) {
    h.update(rel + '\0');
    h.update(fs.readFileSync(path.join(corpusRoot, rel)));
    h.update('\0');
  }
  return h.digest('hex');
}
// The pinned version comes from tools/oracle/package.json, so replay works without installing yls (CI).
const oracleVersion = JSON.parse(fs.readFileSync(path.join(repoRoot, 'tools/oracle/package.json'), 'utf8')).dependencies['yaml-language-server'];
if (opts.mode !== 'replay' && !opts.selfTest) {
  const installedPkg = path.join(oraclePkg, 'package.json');
  const installed = fs.existsSync(installedPkg) ? JSON.parse(fs.readFileSync(installedPkg, 'utf8')).version : null;
  if (installed !== oracleVersion) {
    console.error('error: pinned oracle is yaml-language-server ' + oracleVersion + ' but installed is ' + installed + '. Run npm ci --prefix tools/oracle.');
    process.exit(2);
  }
}

/** A perFile category may limit its inputs with accept(rel, set) (schema-diagnostics: only the schemastore test files). */
const inputsOf = (cat) => {
  if (!cat.perFile) return cat.inputs;
  const fs_ = cat.accept ? files.filter((f) => cat.accept(f, opts.set)) : files;
  return opts.sample > 0 && opts.sample < fs_.length ? Array.from({ length: opts.sample }, (_, i) => fs_[Math.floor((i * fs_.length) / opts.sample)]) : fs_;
};

// ---- running one server over all categories
const settings = defaultSettings();
const initializationOptions = { handledSchemaProtocols: ['file'] };
const normCtx = { corpusRoot, repoRoot };

async function runServer(command, label) {
  const results = {}; // category -> { inputKey: normalized result }
  for (const cat of categories) {
    const ctx = { mode: opts.mode, role: label, set: opts.set, extraClients: [], spawn: (s = settings, requestHandlers) => new LspClient(command, { settings: s, sampleRss: false, requestHandlers }), settings, initializationOptions, corpusRoot };
    if (cat.settings) ctx.settings = cat.settings(ctx); // optional per-category settings and server-request handlers
    const inputs = inputsOf(cat);
    results[cat.name] = {};
    try {
      if (cat.perFile) {
        ctx.client = ctx.spawn(ctx.settings, cat.requestHandlers?.(ctx));
        await ctx.client.request('initialize', { processId: process.pid, rootUri: null, capabilities: cat.capabilities ? cat.capabilities(vscodeCapabilities()) : vscodeCapabilities(), initializationOptions });
        ctx.client.notify('initialized', {});
        ctx.client.notify('workspace/didChangeConfiguration', { settings: ctx.settings });
        await cat.setup?.(ctx);
      }
      const runOne = async (key) => {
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
      };
      // cat.concurrency: how many inputs are in flight on the one server (the diagnostics wait is mostly yls's 200 ms debounce).
      let next = 0;
      await Promise.all(Array.from({ length: Math.min(cat.concurrency ?? 1, inputs.length) }, async () => {
        while (next < inputs.length) await runOne(inputs[next++]);
      }));
      // Keep the recorded key order stable whatever the completion order was.
      results[cat.name] = Object.fromEntries(inputs.map((k) => [k, results[cat.name][k]]));
    } finally {
      ctx.client?.kill();
      for (const c of ctx.extraClients) c.kill(); // clients a category started itself (tools/parity/structure.mjs)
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
  // meta.json keeps one corpus hash per recorded set, so recording all and full (or one category) never drops the other.
  const metaPath = path.join(recordedDir, 'meta.json');
  const old = fs.existsSync(metaPath) ? JSON.parse(fs.readFileSync(metaPath, 'utf8')) : {};
  const sets = old.oracleVersion === oracleVersion ? { ...(old.sets ?? (old.set ? { [old.set]: old.corpusHash } : {})) } : {};
  sets[opts.set] = corpusHash();
  writeJson(metaPath, { oracleVersion, sets: Object.fromEntries(Object.keys(sets).sort().map((k) => [k, sets[k]])) });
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
  const recordedHash = meta.sets ? meta.sets[opts.set] : meta.set === opts.set ? meta.corpusHash : undefined;
  if (recordedHash && recordedHash !== corpusHash()) {
    console.error('warning: the corpus changed since recording (hash differs); re-record for exact results.');
  }
  const out = {};
  for (const cat of categories) {
    out[cat.name] = {};
    for (const key of inputsOf(cat)) {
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
    if (!keys.length && cat.accept) continue; // a category limited by accept() has no inputs on this set
    for (const key of keys) {
      const o = oracle[cat.name][key];
      const c = candidate[cat.name][key];
      if (o === undefined) { mismatches.push({ key, diff: [], note: 'no oracle result' }); continue; }
      const { oracle: no, candidate: nc, applied } = applyDifferences(o, c, { category: cat.name, input: key });
      const d = diff(no, nc);
      if (d.length) mismatches.push({ key, diff: d, applied });
    }
    summary.push({ category: cat.name, total: keys.length, passed: keys.length - mismatches.length, mismatches });
    if (cat.name === 'diagnostics') {
      // Syntax-diagnostic parity gate (docs/PLAN.md): the same results, limited to files no schema applies to.
      // Schema store is off and there are no yaml.schemas, so only a $schema modeline or a root $schema key associates one.
      const schemaFree = keys.filter((k) => !hasSchemaAssociation(k));
      const bad = mismatches.filter((m) => schemaFree.includes(m.key));
      summary.push({ category: 'syntax-diagnostics', derived: true, total: schemaFree.length, passed: schemaFree.length - bad.length, mismatches: [] });
    }
    if (cat.name === 'completion') {
      // Completion parity gate (docs/PLAN.md): label, kind, insertText, filterText, sortText and textEdit.newText of each item.
      const bad = mismatches.filter((m) => {
        if (m.note) return true;
        const { oracle: no, candidate: nc } = applyDifferences(oracle[cat.name][m.key], candidate[cat.name][m.key], { category: 'completion-core', input: m.key });
        return diff({ positions: no?.positions, core: no?.core }, { positions: nc?.positions, core: nc?.core }).length > 0;
      });
      summary.push({ category: 'completion-core', derived: true, total: keys.length, passed: keys.length - bad.length, mismatches: [] });
    }
  }
  return summary;
}

/** True when yls would associate a schema with the file without settings: a modeline or a top-level $schema key. */
function hasSchemaAssociation(rel) {
  let text;
  try { text = fs.readFileSync(path.join(corpusRoot, rel), 'utf8'); } catch { return false; }
  return /yaml-language-server:\s*\$schema=/.test(text) || /^["']?\$schema["']?\s*:/m.test(text);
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

// ---- baseline (tools/parity/baseline.json): the candidate's parity per set and category.
// --write-baseline (replay only) stores the current numbers for --set; --check fails on regressions.
const baselinePath = path.join(here, 'baseline.json');
const pct = (s) => (s.total ? Number(((100 * s.passed) / s.total).toFixed(1)) : 0);

function writeBaseline(summary) {
  const base = fs.existsSync(baselinePath) ? JSON.parse(fs.readFileSync(baselinePath, 'utf8')) : { sets: {} };
  base.oracleVersion = oracleVersion;
  // A category at 0 passed cannot regress, so it is left out until it passes something (--self-test needs that).
  base.sets[opts.set] = Object.fromEntries(summary.filter((s) => s.passed > 0).map((s) => [s.category, { passed: s.passed, total: s.total, percent: pct(s) }]));
  base.sets = Object.fromEntries(Object.keys(base.sets).sort().map((k) => [k, base.sets[k]]));
  writeJson(baselinePath, base);
  console.log('wrote ' + path.relative(repoRoot, baselinePath) + ' for set ' + opts.set);
}

/** Returns true when nothing regressed versus baseline.json; prints what did. */
function checkAgainstBaseline(summary, err = console.error) {
  if (!fs.existsSync(baselinePath)) { err('check: no baseline.json; run cargo xtask parity-baseline'); return false; }
  const base = JSON.parse(fs.readFileSync(baselinePath, 'utf8'));
  if (base.oracleVersion !== oracleVersion) { err('check: baseline is for oracle ' + base.oracleVersion + ', pinned is ' + oracleVersion); return false; }
  const want = base.sets[opts.set];
  if (!want) { err('check: baseline.json has no set "' + opts.set + '"'); return false; }
  const have = Object.fromEntries(summary.map((s) => [s.category, s]));
  const problems = [];
  for (const [name, b] of Object.entries(want)) {
    if (opts.categories.length && !opts.categories.includes(name)) continue;
    const s = have[name];
    if (!s) problems.push(name + ': category disappeared (baseline ' + b.passed + '/' + b.total + ')');
    else if (s.passed < b.passed || pct(s) < b.percent) {
      problems.push(name + ': regressed from ' + b.passed + '/' + b.total + ' = ' + b.percent + '% to ' + s.passed + '/' + s.total + ' = ' + pct(s) + '%');
    }
  }
  for (const p of problems) err('REGRESSION ' + p);
  if (problems.length) err('see ' + path.relative(repoRoot, path.join(outDir, 'report.md')));
  else console.log('check: no regression versus baseline.json (set ' + opts.set + ')');
  return !problems.length;
}

// ---- self-test: no server, no yls. The recordings compared with themselves must be 100% and
// regression-free; one changed leaf must show up as a mismatch and as a REGRESSION.
function leafPaths(value, trail = []) {
  if (value === null || typeof value !== 'object') return [trail];
  return Object.entries(value).flatMap(([k, v]) => leafPaths(v, [...trail, k]));
}

function selfTest() {
  const recorded = loadRecorded();
  const clone = () => structuredClone(recorded);
  const failures = [];
  const same = compare(recorded, clone());
  const bad = same.reduce((n, s) => n + s.mismatches.length, 0);
  if (bad || !same.length || same.some((s) => !s.total)) failures.push('identical recordings did not match 100%');
  if (!checkAgainstBaseline(same, (m) => failures.push('identical recordings: ' + m))) failures.push('identical recordings regressed versus baseline.json');

  // Change one leaf (the first one the DIFFERENCES rules do not mask) and expect it to be caught.
  let caught = false;
  // Only categories with a baseline entry can produce a REGRESSION (a category without one is new, not regressed).
  const baselined = JSON.parse(fs.readFileSync(baselinePath, 'utf8')).sets[opts.set] ?? {};
  outer: for (const cat of Object.keys(recorded).filter((c) => c in baselined)) {
    for (const key of Object.keys(recorded[cat])) {
      for (const trail of leafPaths(recorded[cat][key])) {
        if (!trail.length) continue;
        const changed = clone();
        let holder = changed[cat][key];
        for (const k of trail.slice(0, -1)) holder = holder[k];
        const last = trail[trail.length - 1];
        holder[last] = typeof holder[last] === 'string' ? holder[last] + ' (changed)' : typeof holder[last] === 'number' ? holder[last] + 1 : !holder[last];
        const summary = compare(recorded, changed);
        if (!summary.some((s) => s.mismatches.length)) continue;
        const messages = [];
        const ok = checkAgainstBaseline(summary, (m) => messages.push(m));
        if (ok || !messages.some((m) => m.startsWith('REGRESSION'))) failures.push('a changed value in ' + cat + '/' + key + ' was not reported as a REGRESSION');
        caught = true;
        break outer;
      }
    }
  }
  if (!caught) failures.push('no changed leaf produced a mismatch');
  for (const f of failures) console.error('self-test: FAILED: ' + f);
  if (!failures.length) console.log('self-test: ok');
  return failures.length === 0;
}

// ---- main
if (opts.selfTest) process.exit(selfTest() ? 0 : 1);
if (opts.mode === 'record') {
  record(await runServer(serverCmd.length ? serverCmd : ORACLE_CMD, 'oracle'));
  process.exit(0);
}
const candidate = await runServer(serverCmd, 'candidate');
const oracle = opts.mode === 'replay' ? loadRecorded() : await runServer(ORACLE_CMD, 'oracle');
const summary = compare(oracle, candidate);
report(summary, 'mode: ' + opts.mode + ', set: ' + opts.set + ', oracle: yaml-language-server ' + oracleVersion + ', candidate: `' + serverCmd.join(' ') + '`');
if (opts.writeBaseline) writeBaseline(summary);
process.exit(opts.check && !checkAgainstBaseline(summary) ? 1 : 0);
