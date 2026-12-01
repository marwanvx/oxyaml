// Category "symbols": textDocument/documentSymbol per file, in the four shapes yls has:
//   hierarchical (client advertises hierarchicalDocumentSymbolSupport, the default client) and flat (it does not),
//   each unlimited (yaml.maxItemsComputed 5000) and limited (LIMIT = 10, with the yaml/resultLimitReached text).
// Arrays keep the server's order (symbol order is the document order; nothing is sorted).
import { compact, limitedRequest, outcome, variantClient, withDocument } from '../structure.mjs';

const LIMIT = 10;
const count = (r) => (Array.isArray(r) ? r.reduce((n, s) => n + 1 + count(s.children), 0) : 0);

export default {
  name: 'symbols',
  perFile: true,
  concurrency: 64, // limited runs wait ~2 s for the notification; the server answers the rest in microseconds
  async run(ctx, input) {
    const params = { textDocument: { uri: input.uri } };
    const flat = await variantClient(ctx, 'flat', { caps: (c) => { c.textDocument.documentSymbol.hierarchicalDocumentSymbolSupport = false; return c; } });
    const hierLim = await variantClient(ctx, 'hier-limit', { yaml: { maxItemsComputed: LIMIT } });
    const flatLim = await variantClient(ctx, 'flat-limit', { yaml: { maxItemsComputed: LIMIT }, caps: (c) => { c.textDocument.documentSymbol.hierarchicalDocumentSymbolSupport = false; return c; } });
    const ask = (c) => withDocument(c, input, async () => outcome(await c.request('textDocument/documentSymbol', params)));
    const [hierarchical, flatRes] = await Promise.all([ask(ctx.client), ask(flat)]);
    // The limit is per document root, so more than LIMIT symbols in total may still not exceed it; then no notification comes (and we wait for nothing).
    const [hl, fl] = await Promise.all([
      limitedRequest(ctx, hierLim, input, 'textDocument/documentSymbol', params, { unlimited: hierarchical, expectLimit: count(hierarchical) > LIMIT }),
      limitedRequest(ctx, flatLim, input, 'textDocument/documentSymbol', params, { unlimited: flatRes, expectLimit: Array.isArray(flatRes) && flatRes.length > LIMIT }),
    ]);
    return { hierarchical: compact(ctx, hierarchical), flat: compact(ctx, flatRes), limit: LIMIT, hierarchicalLimited: hl, flatLimited: fl };
  },
};
