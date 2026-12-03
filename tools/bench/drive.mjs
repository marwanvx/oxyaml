// Minimal LSP client that times a language server on one YAML file.
// The schema is associated with *.yaml through the yaml.schemas setting, the way editors do it.
// Peak RSS is read from /proc, so memory numbers are Linux only (other fields work everywhere).
// The LSP plumbing lives in tools/lsp/client.mjs (shared with tools/parity).
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { LspClient, defaultSettings } from '../lsp/client.mjs';

const args = process.argv.slice(2);
const sep = args.indexOf('--');
const command = args.slice(sep + 1);
const { values, positionals } = parseArgs({
  args: args.slice(0, sep), allowPositionals: true,
  options: { 'init-only': { type: 'boolean' }, runs: { type: 'string' } },
});
const runs = Number(values.runs ?? 1);
if (sep === -1 || !command.length || positionals.length !== 2
  || !/^\d+$/.test(values.runs ?? '1') || !Number.isSafeInteger(runs) || runs < 1) {
  console.error('usage: node drive.mjs [--init-only] [--runs N] <file.yaml> <schema.json> -- <server command> [args...]');
  process.exit(2);
}
const [filePath, schemaPath] = positionals.map((p) => path.resolve(p));
const settings = defaultSettings({ schemas: { [pathToFileURL(schemaPath).href]: '*.yaml' } });
const rootUri = pathToFileURL(path.dirname(filePath)).href;
const uri = pathToFileURL(filePath).href;
const text = fs.readFileSync(filePath, 'utf8');
const lines = text.split('\n');
const line = lines.findLastIndex((l) => l.includes('replicas:'));
const imageLine = lines.findLastIndex((l) => l.includes('image: nginx'));
const now = () => performance.now();
const rounded = (n) => Number(n.toFixed(1));
const ms = (start) => rounded(now() - start);

async function run() {
  let t = now();
  const client = new LspClient(command, { settings });
  const notify = (method, params) => client.notify(method, params);
  const request = async (method, params) => {
    const response = await client.request(method, params);
    if (response.error) throw new Error(`${method}: ${response.error.message}`);
    return response.result;
  };
  const diagnostics = async (version, action) => {
    const message = await client.diagnostics(uri, version, { timeoutMs: 60000 });
    if (!message) throw new Error(`timeout waiting for diagnostics after ${action}`);
    return message.params.diagnostics;
  };
  const open = (version) => {
    const wait = diagnostics(version, 'didOpen');
    notify('textDocument/didOpen', { textDocument: { uri, languageId: 'yaml', version, text } });
    return wait;
  };
  try {
    await request('initialize', {
      processId: process.pid,
      rootUri,
      capabilities: {
        textDocument: { publishDiagnostics: { versionSupport: true }, completion: { completionItem: { snippetSupport: true } }, synchronization: {} },
        workspace: { configuration: true },
      },
    });
    const out = { initMs: ms(t) };
    if (values['init-only']) return { ...out, peakRssMB: client.peakRssMB };
    notify('initialized', {});
    notify('workspace/didChangeConfiguration', { settings });

    let version = 1;
    t = now();
    const coldDiagnostics = await open(version);
    out.openToDiagMs = ms(t);
    out.diagCount = coldDiagnostics.length;
    out.sample = [...new Set(coldDiagnostics.map((d) => d.message))].slice(0, 4);

    // Both oxyaml and yls publish an empty list on close, with no version to distinguish it from reopen.
    const closed = diagnostics(version, 'didClose');
    notify('textDocument/didClose', { textDocument: { uri } });
    if ((await closed).length) throw new Error('expected empty diagnostics after didClose');
    t = now();
    await open(++version);
    out.warmOpenToDiagMs = ms(t);

    // 10 incremental edits on the last `replicas:` line, every second one a schema error.
    let current = lines[line];
    let total = 0;
    for (let k = 0; k < 10; k++) {
      const next = '  replicas: ' + (k % 2 ? '"bad"' : String(k + 1));
      t = now();
      const wait = diagnostics(++version, 'didChange');
      notify('textDocument/didChange', {
        textDocument: { uri, version },
        contentChanges: [{ range: { start: { line, character: 0 }, end: { line, character: current.length } }, text: next }],
      });
      const editedDiagnostics = await wait;
      total += now() - t;
      current = next;
      if (k === 1) out.badEdit = editedDiagnostics.filter((d) => /bad|integer|type/i.test(d.message)).map((d) => d.message).slice(0, 2);
    }
    out.editToDiagAvgMs = rounded(total / 10);

    t = now();
    const completion = await request('textDocument/completion', { textDocument: { uri }, position: { line: imageLine, character: 10 } });
    out.completionMs = ms(t);
    out.completionItems = (completion?.items ?? completion ?? []).length;
    t = now();
    await request('textDocument/hover', { textDocument: { uri }, position: { line, character: 4 } });
    out.hoverMs = ms(t);
    out.peakRssMB = client.peakRssMB;
    return out;
  } finally {
    client.kill();
    await client.exited;
  }
}

const results = [];
for (let i = 0; i < runs; i++) results.push(await run());
const out = { ...results[0] };
if (values.runs !== undefined) {
  out.runs = runs;
  out.stats = {};
  for (const [key, value] of Object.entries(results[0])) {
    if (typeof value !== 'number' && value !== null) continue;
    const samples = results.map((result) => result[key]);
    let median = null;
    if (samples.every(Number.isFinite)) {
      samples.sort((a, b) => a - b);
      const lower = samples[Math.floor((runs - 1) / 2)];
      const upper = samples[Math.floor(runs / 2)];
      median = Number(((lower + upper) / 2).toFixed(2));
    }
    out[key] = median;
    out.stats[key] = { median, min: median === null ? null : samples[0], max: median === null ? null : samples.at(-1) };
  }
}
console.log(JSON.stringify(out));
