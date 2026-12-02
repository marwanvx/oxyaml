// Category "schema-diagnostics": the diagnostics category on the schemastore test and negative_test files, each
// associated with its schema through yaml.schemas (set full only; other sets have no inputs). Same run() as diagnostics.
// Remote schemas ($ref to https://json.schemastore.org/...) are answered offline from src/schemas/json through
// yaml/registerContentRequest + vscode/content; any other URL is a JSON-RPC error. Asked URLs are counted per host on exit.
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { defaultSettings } from '../../lsp/client.mjs';
import diagnostics from './diagnostics.mjs';

const RE = /^data\/schemastore\/src\/(test|negative_test)\/([^/]+)\/[^/]+$/;
const store = (ctx) => path.join(ctx.corpusRoot, 'data/schemastore/src/schemas/json');
const hasSchema = (name) => fs.existsSync(path.join(new URL('../../corpus/data/schemastore/src/schemas/json/', import.meta.url).pathname, name + '.json'));

const asked = new Map(); // host -> { count, unknown: Set }
process.on('exit', () => {
  for (const [h, v] of asked) console.error('vscode/content ' + h + ': ' + v.count + ' request(s), ' + v.unknown.size + ' unanswered' + (v.unknown.size ? ' e.g. ' + [...v.unknown].slice(0, 5).join(' ') : ''));
});

export default {
  ...diagnostics,
  name: 'schema-diagnostics',
  accept: (rel, set) => set === 'full' && RE.test(rel) && hasSchema(RE.exec(rel)[2]),
  settings(ctx) {
    if (ctx.set !== 'full') return defaultSettings();
    const names = new Set(fs.readdirSync(store(ctx)).map((f) => f.replace(/\.json$/, '')));
    const schemas = {};
    for (const n of [...names].sort()) {
      const dirs = ['test', 'negative_test'].filter((d) => fs.existsSync(path.join(ctx.corpusRoot, 'data/schemastore/src', d, n)));
      if (dirs.length) schemas[pathToFileURL(path.join(store(ctx), n + '.json')).href] = dirs.map((d) => 'data/schemastore/src/' + d + '/' + n + '/*');
    }
    return defaultSettings({ schemas });
  },
  requestHandlers(ctx) {
    return {
      'vscode/content': async (url) => {
        const u = new URL(url);
        const e = asked.get(u.host) ?? asked.set(u.host, { count: 0, unknown: new Set() }).get(u.host);
        e.count++;
        const m = u.host === 'json.schemastore.org' && /^\/([^/]+?)(\.json)?$/.exec(u.pathname);
        const p = m && path.join(store(ctx), m[1] + '.json');
        if (!p || !fs.existsSync(p)) { e.unknown.add(url); throw new Error('offline: ' + url); }
        return fs.readFileSync(p, 'utf8');
      },
    };
  },
  setup: (ctx) => ctx.client.notify('yaml/registerContentRequest'),
};
