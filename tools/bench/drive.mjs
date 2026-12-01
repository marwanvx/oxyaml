// Minimal LSP client that times a language server on one YAML file.
// Usage: node tools/bench/drive.mjs <file.yaml> <schema.json> -- <server command> [args...]
// The schema is associated with *.yaml through the yaml.schemas setting, the way editors do it.
// Peak RSS is read from /proc, so memory numbers are Linux only (other fields work everywhere).
// The LSP plumbing lives in tools/lsp/client.mjs (shared with tools/parity).
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { LspClient, defaultSettings } from '../lsp/client.mjs';

// --init-only: stop after the initialize round trip (for servers without diagnostics, completion or hover yet).
const initOnly = process.argv[2] === '--init-only';
if (initOnly) process.argv.splice(2, 1);
const sep = process.argv.indexOf('--');
if (sep !== 4 || process.argv.length < 6) {
  console.error('usage: node drive.mjs <file.yaml> <schema.json> -- <server command> [args...]');
  process.exit(2);
}
const filePath = path.resolve(process.argv[2]);
const schemaUri = pathToFileURL(path.resolve(process.argv[3])).href;
const settings = defaultSettings({ schemas: { [schemaUri]: '*.yaml' } });

const client = new LspClient(process.argv.slice(sep + 1), { settings });
const request = (m, p) => client.request(m, p);
const notify = (m, p) => client.notify(m, p);
const diagnostics = (uri, v) => client.diagnostics(uri, v);
const now = () => performance.now();
const ms = (t) => Number((now() - t).toFixed(1));

const uri = pathToFileURL(filePath).href;
const text = fs.readFileSync(filePath, 'utf8');
const out = {};
let t = now();
await request('initialize', {
  processId: process.pid,
  rootUri: pathToFileURL(path.dirname(filePath)).href,
  capabilities: {
    textDocument: { publishDiagnostics: { versionSupport: true }, completion: { completionItem: { snippetSupport: true } }, synchronization: {} },
    workspace: { configuration: true },
  },
});
notify('initialized', {});
notify('workspace/didChangeConfiguration', { settings });
out.initMs = ms(t);
if (initOnly) {
  out.peakRssMB = client.peakRssMB;
  client.kill();
  console.log(JSON.stringify(out));
  process.exit(0);
}

t = now();
let wait = diagnostics(uri, 1);
notify('textDocument/didOpen', { textDocument: { uri, languageId: 'yaml', version: 1, text } });
let msg = await wait;
out.openToDiagMs = ms(t);
out.diagCount = msg.params.diagnostics.length;
out.sample = [...new Set(msg.params.diagnostics.map((d) => d.message))].slice(0, 4);

// 10 incremental edits on the last `replicas:` line, every second one a schema error.
const lines = text.split('\n');
const line = lines.findLastIndex((l) => l.includes('replicas:'));
let current = lines[line];
let total = 0;
let version = 1;
for (let k = 0; k < 10; k++) {
  const next = '  replicas: ' + (k % 2 ? '"bad"' : String(k + 1));
  t = now();
  wait = diagnostics(uri, ++version);
  notify('textDocument/didChange', {
    textDocument: { uri, version },
    contentChanges: [{ range: { start: { line, character: 0 }, end: { line, character: current.length } }, text: next }],
  });
  msg = await wait;
  total += now() - t;
  current = next;
  if (k === 1) out.badEdit = msg.params.diagnostics.filter((d) => /bad|integer|type/i.test(d.message)).map((d) => d.message).slice(0, 2);
}
out.editToDiagAvgMs = Number((total / 10).toFixed(1));

const imageLine = lines.findLastIndex((l) => l.includes('image: nginx'));
t = now();
const completion = await request('textDocument/completion', { textDocument: { uri }, position: { line: imageLine, character: 10 } });
out.completionMs = ms(t);
out.completionItems = (completion.result?.items ?? completion.result ?? []).length;
t = now();
await request('textDocument/hover', { textDocument: { uri }, position: { line, character: 4 } });
out.hoverMs = ms(t);
out.peakRssMB = client.peakRssMB;

client.kill();
console.log(JSON.stringify(out));
process.exit(0);
