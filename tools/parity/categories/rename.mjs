// Category "rename": textDocument/prepareRename and textDocument/rename (newName "renamed") on every
// anchor and alias (cap 20), plus one rename with an invalid newName ("bad name") per file that has one.
import { anchorPositions } from '../positions.mjs';
import { compact, outcome, withDocument } from '../structure.mjs';

export default {
  name: 'rename',
  perFile: true,
  concurrency: 16,
  async run(ctx, input) {
    const positions = anchorPositions(input.rel, input.text);
    if (!positions.length) return { positions: [], results: compact(ctx, []), invalidRename: null };
    return withDocument(ctx.client, input, async (c) => {
      const results = [];
      let invalidTarget = null;
      for (const position of positions) {
        const prepare = outcome(await c.request('textDocument/prepareRename', { textDocument: { uri: input.uri }, position }));
        const rename = outcome(await c.request('textDocument/rename', { textDocument: { uri: input.uri }, position, newName: 'renamed' }));
        if (!invalidTarget && prepare != null && !prepare.error) invalidTarget = position;
        results.push({ prepare, rename });
      }
      invalidTarget ??= positions[0];
      const bad = outcome(await c.request('textDocument/rename', { textDocument: { uri: input.uri }, position: invalidTarget, newName: 'bad name' }));
      return {
        positions,
        results: compact(ctx, results),
        invalidRename: { position: invalidTarget, result: bad },
      };
    });
  },
};
