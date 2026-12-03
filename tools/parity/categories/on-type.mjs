// Category "on-type": newline formatting at the starts of sampled corpus lines.
import { onTypePositions } from '../positions.mjs';
import { outcome, withDocument } from '../structure.mjs';

export default {
  name: 'on-type',
  perFile: true,
  concurrency: 16,
  async run(ctx, input) {
    const positions = onTypePositions(input.rel, input.text);
    if (!positions.length) return { positions, results: [] };
    const results = await withDocument(ctx.client, input, async (client) => {
      const edits = [];
      for (const position of positions) {
        edits.push(outcome(await client.request('textDocument/onTypeFormatting', {
          textDocument: { uri: input.uri }, position, ch: '\n',
          options: { tabSize: 2, insertSpaces: true },
        })));
      }
      return edits;
    });
    return { positions, results };
  },
};
