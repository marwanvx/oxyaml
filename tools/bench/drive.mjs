// Minimal LSP client that times a language server on one YAML file.
// Usage: node tools/bench/drive.mjs <file.yaml> <schema.json> -- <server command> [args...]
// The schema is associated with *.yaml through the yaml.schemas setting, the way editors do it.
// Peak RSS is read from /proc, so memory numbers are Linux only (other fields work everywhere).
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const sep = process.argv.indexOf('--');
if (sep !== 4 || process.argv.length < 6) {
  console.error('usage: node drive.mjs <file.yaml> <schema.json> -- <server command> [args...]');
  process.exit(2);
}
const filePath = path.resolve(process.argv[2]);
const schemaUri = pathToFileURL(path.resolve(process.argv[3])).href;
const [cmd, ...args] = process.argv.slice(sep + 1);
const settings = {
  yaml: { validate: true, completion: true, hover: true, schemaStore: { enable: false }, maxItemsComputed: 5000, schemas: { [schemaUri]: '*.yaml' } },
  http: { proxy: '', proxyStrictSSL: true },
  '[yaml]': {},
  editor: { tabSize: 2, insertSpaces: true },
};
const section = (name) => (name ? name.split('.').reduce((o, k) => (o == null ? null : o[k] ?? null), settings) : settings);

const server = spawn(cmd, args, { stdio: ['pipe', 'pipe', 'ignore'] });
let peakKb = 0;
const sampler = setInterval(() => {
  try {
    const m = /VmRSS:\s+(\d+)/.exec(fs.readFileSync(`/proc/${server.pid}/status`, 'utf8'));
    if (m) peakKb = Math.max(peakKb, Number(m[1]));
  } catch {}
}, 10);

let buf = Buffer.alloc(0);
let nextId = 0;
const pending = new Map();
const diagWaiters = [];
const send = (msg) => {
  const s = JSON.stringify(msg);
  server.stdin.write(`Content-Length: ${Buffer.byteLength(s)}\r\n\r\n${s}`);
};
server.stdout.on('data', (chunk) => {
  buf = Buffer.concat([buf, chunk]);
  for (;;) {
    const h = buf.indexOf('\r\n\r\n');
    if (h < 0) return;
    const len = Number(/Content-Length: (\d+)/i.exec(buf.subarray(0, h).toString())[1]);
    if (buf.length < h + 4 + len) return;
    const msg = JSON.parse(buf.subarray(h + 4, h + 4 + len).toString());
    buf = buf.subarray(h + 4 + len);
    if (msg.id !== undefined && !msg.method) {
      pending.get(msg.id)?.(msg);
      pending.delete(msg.id);
    } else if (msg.method === 'textDocument/publishDiagnostics') {
      for (let i = diagWaiters.length - 1; i >= 0; i--) {
        const w = diagWaiters[i];
        if (w.uri === msg.params.uri && (msg.params.version === undefined || msg.params.version === w.version)) {
          diagWaiters.splice(i, 1);
          w.resolve(msg);
        }
      }
    } else if (msg.id !== undefined && msg.method) {
      const result = msg.method === 'workspace/configuration' ? msg.params.items.map((it) => section(it.section)) : null;
      send({ jsonrpc: '2.0', id: msg.id, result });
    }
  }
});
const request = (method, params) =>
  new Promise((resolve) => {
    const id = ++nextId;
    pending.set(id, resolve);
    send({ jsonrpc: '2.0', id, method, params });
  });
const notify = (method, params) => send({ jsonrpc: '2.0', method, params });
const diagnostics = (uri, version) => new Promise((resolve) => diagWaiters.push({ uri, version, resolve }));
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
out.peakRssMB = process.platform === 'linux' ? Number((peakKb / 1024).toFixed(1)) : null;

clearInterval(sampler);
server.kill();
console.log(JSON.stringify(out));
process.exit(0);
