// Category "links": textDocument/documentLink once per file.
import { compact, outcome, withDocument } from '../structure.mjs';

export default {
  name: 'links',
  perFile: true,
  concurrency: 16,
  async run(ctx, input) {
    const res = await withDocument(ctx.client, input, (c) => c.request('textDocument/documentLink', { textDocument: { uri: input.uri } }));
    return { links: compact(ctx, outcome(res)) };
  },
};
