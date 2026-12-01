// Category "folding": textDocument/foldingRange per file, three runs (each on its own server, as yls reads its inputs once):
//   default      : client foldingRange.rangeLimit 5000, lineFoldingOnly true (vscodeCapabilities), maxItemsComputed 5000;
//   capsLimit    : client rangeLimit 5 and lineFoldingOnly false. yls limits with `maxItemsComputed || capabilities.rangeLimit` and
//                  maxItemsComputed is never 0 (0 becomes 5000), so the client's rangeLimit never applies, and yls passes lineFoldingOnly on
//                  but never reads it: this run must equal default (recorded as "same-as-default"). It pins both facts;
//   limited      : yaml.maxItemsComputed 5 (with the yaml/resultLimitReached text, "folding ranges").
// Folding ranges keep the server's order (visit order of the tree: parent before children, document by document); nothing is sorted.
import { compact, limitedRequest, outcome, variantClient, withDocument } from '../structure.mjs';

const LIMIT = 5;

export default {
  name: 'folding',
  perFile: true,
  concurrency: 64,
  async run(ctx, input) {
    const params = { textDocument: { uri: input.uri } };
    const capsClient = await variantClient(ctx, 'caps', { caps: (c) => { Object.assign(c.textDocument.foldingRange, { rangeLimit: LIMIT, lineFoldingOnly: false }); return c; } });
    const limited = await variantClient(ctx, 'limit', { yaml: { maxItemsComputed: LIMIT } });
    const ask = (c) => withDocument(c, input, async () => outcome(await c.request('textDocument/foldingRange', params)));
    const [def, caps] = await Promise.all([ask(ctx.client), ask(capsClient)]);
    const lim = await limitedRequest(ctx, limited, input, 'textDocument/foldingRange', params, { unlimited: def, expectLimit: Array.isArray(def) && def.length > LIMIT });
    return { default: compact(ctx, def), capsLimit: JSON.stringify(caps) === JSON.stringify(def) ? 'same-as-default' : compact(ctx, caps), limit: LIMIT, limited: lim };
  },
};
