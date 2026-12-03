// Category "code-actions": quick fixes from pushed diagnostics and range-based refactors.
import { compact, outcome, variantClient } from '../structure.mjs';
import diagnostics, { withPublishedDiagnostics } from './diagnostics.mjs';
import { styleYamlSettings } from './style-diagnostics.mjs';

async function askActions(ctx, client, input, ranges) {
  return withPublishedDiagnostics(ctx, client, input, async (diagnostics) => {
    const params = { textDocument: { uri: input.uri }, context: { diagnostics } };
    const results = {};
    for (const [key, range] of Object.entries(ranges)) {
      const res = await client.request('textDocument/codeAction', { ...params, range });
      results[key] = compact(ctx, outcome(res));
    }
    return results;
  });
}

export default {
  name: 'code-actions',
  perFile: true,
  concurrency: 16,
  capabilities: diagnostics.capabilities,
  async run(ctx, input) {
    const lines = input.text.split(/\r\n|\r|\n/);
    const start = { line: 0, character: 0 };
    const ranges = {
      wholeFile: { start, end: { line: lines.length - 1, character: lines.at(-1).length } },
      firstLine: { start, end: { line: 0, character: lines[0].length } },
    };
    const style = await variantClient(ctx, 'style-actions', { caps: diagnostics.capabilities, yaml: styleYamlSettings });
    const [defaultResult, styleResult] = await Promise.all([
      askActions(ctx, ctx.client, input, ranges),
      askActions(ctx, style, input, ranges),
    ]);
    return { default: defaultResult, style: styleResult };
  },
};
