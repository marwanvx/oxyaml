// Category "definition": textDocument/definition on every alias and anchor name (cap 20 per file).
import { anchorPositions } from '../positions.mjs';
import { compact, outcome, withDocument } from '../structure.mjs';

export default {
  name: 'definition',
  perFile: true,
  concurrency: 16,
  async run(ctx, input) {
    const positions = anchorPositions(input.rel, input.text);
    const results = positions.length
      ? await withDocument(ctx.client, input, async (c) => {
        const out = [];
        for (const position of positions) {
          out.push(outcome(await c.request('textDocument/definition', { textDocument: { uri: input.uri }, position })));
        }
        return out;
      })
      : [];
    return { positions, results: compact(ctx, results) };
  },
};
