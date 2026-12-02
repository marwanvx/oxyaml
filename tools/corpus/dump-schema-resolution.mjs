// Dump what yls 2.0.0's YAMLSchemaService makes of every SchemaStore schema (offline), for the oxyaml_schema test.
// Usage: node tools/corpus/dump-schema-resolution.mjs [--only a.json,b.json] [--out file]
// Writes tools/corpus/schema-resolution/expected.json: per schema file the resolve errors (message, code; the AJV
// meta-validation errors are left out, oxyaml does not port them yet), a fingerprint of the resolved schema, or the
// JS exception that rejected the resolution. The Rust twin is crates/oxyaml_schema/src/fingerprint.rs and the test
// crates/oxyaml_schema/tests/corpus.rs (same offline URL mapping: tests/common/mod.rs).
// Fingerprint: one line per path reachable from the root to depth 6 (<json pointer>\t<tag>, tags o a z b:<v> n s:<v>),
// not descending into a container already on the current path, at most 300000 lines; "count:h1:h2" where h1/h2 are
// sums (mod 2^32) of two FNV-1a 32 hashes of the UTF-8 lines.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
const oracle = path.join(root, 'tools/oracle/node_modules');
const svcDir = path.join(oracle, 'yaml-language-server/out/src/languageservice/services');
const schemaDir = path.join(here, 'data/schemastore/src/schemas/json');
const { YAMLSchemaService } = await import(path.join(svcDir, 'yamlSchemaService.js'));

const args = process.argv.slice(2);
const opt = (n) => { const i = args.indexOf(n); return i >= 0 ? args[i + 1] : undefined; };
const only = opt('--only')?.split(',');
const outFile = opt('--out') ?? path.join(here, 'schema-resolution/expected.json');

const refs = path.join(oracle, 'ajv/dist/refs');
function localFile(uri) {
  let u;
  try { u = new URL(uri); } catch { return undefined; }
  if (u.protocol !== 'http:' && u.protocol !== 'https:') return undefined;
  const p = decodeURIComponent(u.pathname);
  if (['json.schemastore.org', 'www.schemastore.org', 'schemastore.org'].includes(u.hostname)) {
    const name = p.slice(1);
    if (!name || name.includes('/') || name.startsWith('.')) return undefined;
    return [name, name + '.json'].map((n) => path.join(schemaDir, n)).find((f) => fs.existsSync(f));
  }
  if (u.hostname === 'json-schema.org') {
    const m = {
      '/draft-07/schema': path.join(refs, 'json-schema-draft-07.json'),
      '/draft-06/schema': path.join(refs, 'json-schema-draft-06.json'),
      '/draft-04/schema': path.join(oracle, 'ajv-draft-04/dist/refs/json-schema-draft-04.json'),
      '/draft/2019-09/schema': path.join(refs, 'json-schema-2019-09/schema.json'),
      '/draft/2020-12/schema': path.join(refs, 'json-schema-2020-12/schema.json'),
    }[p];
    if (m) return m;
    const meta = /^\/draft\/(2019-09|2020-12)\/meta\/([a-z-]+)$/.exec(p);
    if (meta) return path.join(refs, `json-schema-${meta[1]}/meta/${meta[2]}.json`);
  }
  return undefined;
}
// A thrown string is what yls shows as the reason: "Unable to load schema from '<url>': no offline copy."
const requestService = async (uri) => {
  const f = localFile(uri);
  if (!f) throw 'no offline copy';
  return fs.readFileSync(f, 'utf8');
};
const workspaceContext = { resolveRelativePath: (rel, resource) => new URL(rel, resource).toString() };

const MAX_DEPTH = 6, MAX_PATHS = 300000;
const fnv = (seed, bytes) => { let h = seed; for (const b of bytes) h = Math.imul(h ^ b, 16777619) >>> 0; return h; };
function fingerprint(rootValue) {
  let count = 0, h1 = 0, h2 = 0;
  const onPath = new Set();
  const walk = (v, p, depth) => {
    if (count >= MAX_PATHS) return;
    const tag = v === null ? 'z' : typeof v === 'boolean' ? 'b:' + v : typeof v === 'number' ? 'n' : typeof v === 'string' ? 's:' + v : Array.isArray(v) ? 'a' : typeof v === 'object' ? 'o' : 'z';
    const bytes = Buffer.from(p + '\t' + tag, 'utf8');
    count++;
    h1 = (h1 + fnv(0x811c9dc5, bytes)) >>> 0;
    h2 = (h2 + fnv(0x9747b28c, bytes)) >>> 0;
    if (depth >= MAX_DEPTH || v === null || typeof v !== 'object') return;
    if (onPath.has(v)) return;
    onPath.add(v);
    for (const k of Object.keys(v)) walk(v[k], p + '/' + k, depth + 1);
    onPath.delete(v);
  };
  walk(rootValue, '', 0);
  return `${count}:${h1.toString(16).padStart(8, '0')}:${h2.toString(16).padStart(8, '0')}`;
}

const files = fs.readdirSync(schemaDir).filter((f) => f.endsWith('.json')).sort().filter((f) => !only || only.includes(f));
const out = {};
const t0 = Date.now();
const origWarn = console.warn; console.warn = () => {};
for (const f of files) {
  const url = 'https://json.schemastore.org/' + f;
  const svc = new YAMLSchemaService(requestService, workspaceContext);
  const entry = {};
  try {
    const unresolved = await svc.loadSchema(url);
    const resolved = await svc.resolveSchemaContent(unresolved, url, {});
    const errors = resolved.errors.filter((e) => !/is not valid: \n/.test(e.message)).map((e) => [e.message, e.code]);
    if (errors.length) entry.errors = errors;
    entry.fp = fingerprint(resolved.schema);
  } catch (e) {
    entry.thrown = String(e?.message ?? e);
  }
  out[f] = entry;
}
console.warn = origWarn;
fs.mkdirSync(path.dirname(outFile), { recursive: true });
fs.writeFileSync(outFile, JSON.stringify({ oracle: 'yaml-language-server 2.0.0', schemas: out }, null, 1) + '\n');
const withErrors = Object.values(out).filter((e) => e.errors).length, thrown = Object.values(out).filter((e) => e.thrown).length;
console.log(`${files.length} schemas in ${((Date.now() - t0) / 1000).toFixed(1)}s: ${withErrors} with resolve errors, ${thrown} thrown -> ${path.relative(root, outFile)}`);
