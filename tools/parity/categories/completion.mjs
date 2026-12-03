// Category "completion": textDocument/completion at up to 20 deterministic positions per file
// (key starts, value starts, after "- ", empty/whitespace lines at prev/next indent, plus EOF).
// Items are sorted by (sortText ?? label, label, kind) since client sorting decides display order;
// isIncomplete is preserved. On set full, SchemaStore test files get their schemas offline.
import { completionPositions } from '../positions.mjs';
import { schemaStoreRequestHandlers, schemaStoreSettings, schemaStoreSetup } from '../schemastore.mjs';
import { compact, outcome, withDocument } from '../structure.mjs';

const cmpStr = (a, b) => (a < b ? -1 : a > b ? 1 : 0);

function sortItems(items) {
  return [...items].sort((a, b) =>
    cmpStr(String(a.sortText ?? a.label ?? ''), String(b.sortText ?? b.label ?? '')) ||
    cmpStr(String(a.label ?? ''), String(b.label ?? '')) ||
    ((a.kind ?? 0) - (b.kind ?? 0)) ||
    cmpStr(String(a.insertText ?? ''), String(b.insertText ?? '')) ||
    cmpStr(String(a.textEdit?.newText ?? ''), String(b.textEdit?.newText ?? '')) ||
    cmpStr(String(a.filterText ?? ''), String(b.filterText ?? '')) ||
    cmpStr(String(a.detail ?? ''), String(b.detail ?? ''))
  );
}

function normalizeCompletion(res) {
  if (res.error) return outcome(res);
  if (res.result == null) return null;
  const list = Array.isArray(res.result) ? { isIncomplete: false, items: res.result } : res.result;
  return { isIncomplete: Boolean(list.isIncomplete), items: sortItems(list.items ?? []) };
}

function coreItem(it) {
  const out = { label: it.label };
  if (it.kind !== undefined) out.kind = it.kind;
  if (it.insertText !== undefined) out.insertText = it.insertText;
  if (it.filterText !== undefined) out.filterText = it.filterText;
  if (it.sortText !== undefined) out.sortText = it.sortText;
  if (it.textEdit?.newText !== undefined) out.textEdit = { newText: it.textEdit.newText };
  return out;
}

export default {
  name: 'completion',
  perFile: true,
  concurrency: 1, // yls YamlCompletion mutates this.indentation / arrayPrefixIndentation across await
  settings: schemaStoreSettings,
  requestHandlers: schemaStoreRequestHandlers,
  setup: schemaStoreSetup,
  async run(ctx, input) {
    const positions = completionPositions(input.rel, input.text);
    const results = await withDocument(ctx.client, input, async (c) => {
      const out = [];
      for (const position of positions) {
        out.push(normalizeCompletion(await c.request('textDocument/completion', { textDocument: { uri: input.uri }, position })));
      }
      return out;
    });
    const core = results.map((r) => (r == null || r.error ? r : { items: r.items.map(coreItem) }));
    return { positions, results: compact(ctx, results), core: compact(ctx, core) };
  },
};
