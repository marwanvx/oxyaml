// Category "code-lens": textDocument/codeLens once per file with default settings.
import { outcome, withDocument } from '../structure.mjs';

export default {
  name: 'code-lens',
  perFile: true,
  concurrency: 16,
  async run(ctx, input) {
    return withDocument(ctx.client, input, async (c) => outcome(await c.request('textDocument/codeLens', {
      textDocument: { uri: input.uri },
    })));
  },
};
