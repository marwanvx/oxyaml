// Harvest schema-validation cases from yls's own tests, with expectations computed by the oracle.
// Pinned: redhat-developer/yaml-language-server tag 2.0.0, commit 6301340c3dd5386a801605bde244486cc24581e0.
// Usage: node tools/corpus/harvest-yls-schema-tests.mjs <path to yls checkout at that commit>
//
// How: the TS test files are RUN (node type-stripping) against the oracle's compiled languageservice
// (tools/oracle/node_modules/yaml-language-server/out/src) instead of yls's src: a loader maps ../src/* to the oracle,
// 'node:test' to a shim that tracks the current test name, and 'chai' to a permissive stub (assertions are ignored; we
// keep what the oracle returned, not what the test asserted). testHelper.ts is patched in memory so every
// validationHandler.validateTextDocument / languageService.doValidation call is recorded with: the schemas registered in
// the test schema provider, the languageService settings (configure), specificValidatorPaths, the document uri/text,
// the schema fixture files read, and the oracle's diagnostics. Calls that touch the network are dropped (not reproducible).
// Writes tools/corpus/yls-schema-tests/<test-file>-<n>.json, deduped by input across all files, stable order.
// Cases not extracted are counted by reason below.
// COUNTS (2026-12-02, 726 fixtures; the script prints the full table): cases per file: schemaValidation 131, schema2019Validation 376,
// schema2020Validation 195, schema 9, integration 7, multipleDocuments 3, settingsHandlers 3, code-action-schema 2.
// Skipped: needs network 8 calls (schemaValidation 6, integration 2); no schema in case 32 (yamlValidation 25, customTags 7);
// duplicate input 4 (2019); yamlSchemaService 53 tests + schema 52 + diagnostic-filter 27 + others make no validation call
// (schema-service resolution, completion, hover: no diagnostics to expect, not extractable by this method).
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync, fork } from 'node:child_process';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(process.argv[2] ?? '');
const out = path.join(here, 'yls-schema-tests');
const oracle = path.resolve(here, '../oracle/node_modules/yaml-language-server');
const sha = execFileSync('git', ['-C', root, 'rev-parse', 'HEAD']).toString().trim();
if (sha !== '6301340c3dd5386a801605bde244486cc24581e0') throw new Error('wrong yls commit ' + sha);

// Files that call validation (grep validateTextDocument|doValidation); the first three are the brief's targets.
const FILES = ['schemaValidation', 'schema2019Validation', 'schema2020Validation', 'schema', 'yamlSchemaService', 'yamlValidation',
  'customTags', 'multipleDocuments', 'code-action-schema', 'integration', 'settingsHandlers', 'invalid-metaschema', 'diagnostic-filter'];

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'yls-harvest-'));
const u = (p) => pathToFileURL(p).href;
fs.writeFileSync(path.join(tmp, 'shim.mjs'), `
import * as real from 'node:test';
export const { describe, before, after, beforeEach, afterEach, mock, suite, test } = real;
const run = (kind) => (name, ...rest) => {
  const fn = rest.find((f) => typeof f === 'function');
  const opts = rest.find((o) => o && typeof o === 'object') ?? {};
  if (!fn) return real[kind](name, opts);
  const w = fn.length >= 2
    ? function (t, done) { globalThis.__yls_start(t.fullName); return fn.call(this, t, done); }
    : async function (t) { globalThis.__yls_start(t.fullName); return fn.call(this, t); };
  return real[kind](name, opts, w);
};
export const it = Object.assign(run('it'), { skip: real.it.skip, only: real.it.only, todo: real.it.todo });
`);
fs.writeFileSync(path.join(tmp, 'chai.mjs'), 'const p = () => new Proxy(function () {}, { get: (_, k) => (k === "then" ? undefined : p()), apply: () => p() });\nexport const expect = p();\nexport const assert = p();\nexport default { expect, assert };\n');
fs.writeFileSync(path.join(tmp, 'hooks.mjs'), `
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
const { ROOT, ORACLE, TMP } = process.env;
const rootUrl = pathToFileURL(ROOT + '/').href;
const anchor = pathToFileURL(ORACLE + '/package.json').href;
export async function resolve(spec, ctx, next) {
  const parent = ctx.parentURL ?? '';
  if (!parent.startsWith(rootUrl)) return next(spec, ctx);
  if (spec === 'node:test') return { url: pathToFileURL(TMP + '/shim.mjs').href, shortCircuit: true };
  if (spec === 'chai') return { url: pathToFileURL(TMP + '/chai.mjs').href, shortCircuit: true };
  if (spec.startsWith('.')) {
    const abs = fileURLToPath(new URL(spec, parent));
    const srcDir = path.join(ROOT, 'src') + path.sep;
    if (abs.startsWith(srcDir)) return { url: pathToFileURL(path.join(ORACLE, 'out/src', abs.slice(srcDir.length))).href, shortCircuit: true };
    if (abs.endsWith('.js') && !fs.existsSync(abs) && fs.existsSync(abs.slice(0, -3) + '.ts'))
      return { url: pathToFileURL(abs.slice(0, -3) + '.ts').href, shortCircuit: true };
    return next(spec, ctx);
  }
  return next(spec, { ...ctx, parentURL: anchor });
}
export async function load(url, ctx, next) {
  const r = await next(url, ctx);
  if (url.endsWith('/test/utils/testHelper.ts')) {
    const needle = 'languageService.registerCustomSchemaProvider(schemaItSelfCustomSchemaProvider);';
    const s = String(r.source);
    if (!s.includes(needle)) throw new Error('testHelper needle missing');
    return { ...r, source: s.replace(needle, needle + 'globalThis.__yls_hook(serverInit, languageService, yamlSettings, TestCustomSchemaProvider.instance(), languageSettings);') };
  }
  return r;
}
`);
fs.writeFileSync(path.join(tmp, 'preload.mjs'), `
import fs from 'node:fs';
import http from 'node:http';
import https from 'node:https';
import { register } from 'node:module';
import { pathToFileURL } from 'node:url';
register(pathToFileURL(process.env.TMP + '/hooks.mjs').href);
const REC = process.env.YLS_REC, ROOT = process.env.ROOT, FILE = process.env.YLS_FILE;
const log = (o) => fs.appendFileSync(REC, JSON.stringify(o) + '\\n');
let cur = null, net = false, depth = 0;
globalThis.__yls_start = (name) => { cur = name; log({ type: 'test', file: FILE, name }); };
const reads = new Set();
const origRead = fs.promises.readFile;
fs.promises.readFile = function (p, ...a) { if (typeof p === 'string' && p.startsWith(ROOT + '/test/fixtures')) reads.add(p); return origRead.call(this, p, ...a); };
for (const m of [http, https]) { const o = m.request; m.request = function (...a) { net = true; return o.apply(this, a); }; }
const of = globalThis.fetch; globalThis.fetch = function (...a) { net = true; return of.apply(this, a); };
const jsonSafe = (v) => JSON.parse(JSON.stringify(v ?? null));
globalThis.__yls_hook = (serverInit, ls, yamlSettings, provider, initial) => {
  let settings = jsonSafe(initial);
  const cfg = ls.configure.bind(ls);
  ls.configure = (s) => { settings = jsonSafe(s); return cfg(s); };
  const record = async (doc, call) => {
    if (depth++) { try { return await call(); } finally { depth--; } }
    net = false; reads.clear();
    const schemas = provider.schemas.map(([d, uri, schema]) => ({ doc: d, uri, schema: jsonSafe(schema) }));
    const snap = { settings, specificValidatorPaths: jsonSafe(yamlSettings.specificValidatorPaths), disableAdditionalProperties: jsonSafe(yamlSettings.disableAdditionalProperties), validationEnabled: yamlSettings.yamlShouldValidate };
    let res, err = null;
    try { res = await call(); } catch (e) { err = String(e?.message ?? e); } finally { depth--; }
    const files = {}; for (const p of reads) files[p.slice(ROOT.length + 1)] = fs.readFileSync(p, 'utf8');
    log({ type: 'case', file: FILE, test: cur, net, err, input: { uri: doc.uri, languageId: doc.languageId, text: doc.getText(), schemas, ...snap, files }, diagnostics: jsonSafe(res) });
    if (err) throw new Error(err);
    return res;
  };
  const dv = ls.doValidation.bind(ls);
  ls.doValidation = (doc, k) => record(doc, () => dv(doc, k));
  const h = serverInit.validationHandler, vt = h.validateTextDocument.bind(h);
  h.validateTextDocument = (doc) => record(doc, () => vt(doc));
};
`);

const recFile = path.join(tmp, 'rec.jsonl');
for (const f of FILES) {
  const tf = path.join(root, 'test', f + '.test.ts');
  if (!fs.existsSync(tf)) { console.error('missing', tf); continue; }
  await new Promise((res) => {
    const c = fork(tf, [], { stdio: ['ignore', 'ignore', 'ignore', 'ipc'], execArgv: ['--import', u(path.join(tmp, 'preload.mjs'))],
      env: { ...process.env, ROOT: root, ORACLE: oracle, TMP: tmp, YLS_REC: recFile, YLS_FILE: f } });
    const t = setTimeout(() => c.kill('SIGKILL'), 120000);
    c.on('exit', () => { clearTimeout(t); res(); });
  });
}
const recs = fs.existsSync(recFile) ? fs.readFileSync(recFile, 'utf8').trim().split('\n').map((l) => JSON.parse(l.split(root).join('$YLS_SRC'))) : [];
fs.rmSync(tmp, { recursive: true, force: true });

fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(out, { recursive: true });
const stat = {}; const seen = new Map(); const nth = {};
const bump = (f, k) => { ((stat[f] ??= {})[k] ??= 0); stat[f][k]++; };
const withCase = new Set();
for (const r of recs) {
  if (r.type === 'test') { bump(r.file, 'tests'); continue; }
  const hasSchema = r.input.schemas.length > 0 || (r.input.settings?.schemas ?? []).length > 0;
  if (r.net) { bump(r.file, 'skip: needs network'); continue; }
  if (r.err) { bump(r.file, 'skip: oracle threw'); continue; }
  if (!hasSchema) { bump(r.file, 'skip: no schema in case'); continue; }
  const key = JSON.stringify(r.input) + JSON.stringify(r.diagnostics);
  if (seen.has(key)) { seen.get(key).alsoNamed.push(r.test); bump(r.file, 'skip: duplicate'); continue; }
  const n = nth[r.file] = (nth[r.file] ?? 0) + 1;
  const c = { name: r.test, alsoNamed: [], ...r.input, expected: r.diagnostics };
  seen.set(key, c);
  c.__path = path.join(out, r.file + '-' + n + '.json');
  bump(r.file, 'cases'); withCase.add(r.file + ':' + r.test);
}
for (const c of seen.values()) { const p = c.__path; delete c.__path; fs.writeFileSync(p, JSON.stringify(c, null, 2) + '\n'); }
for (const r of recs) if (r.type === 'test' && !withCase.has(r.file + ':' + r.name)) bump(r.file, 'tests without an extracted case');
console.log(JSON.stringify(stat, null, 1));
