// Category "hover": textDocument/hover at up to 20 deterministic positions per file
// (keys, values, and every alias *name), with default settings and a variant client
// with yaml.hoverSchemaSource false and yaml.hoverAnchor false.
import { hoverPositions } from '../positions.mjs';
import { schemaStoreRequestHandlers, schemaStoreSettings, schemaStoreSetup } from '../schemastore.mjs';
import { compact, outcome, variantClient, withDocument } from '../structure.mjs';

async function askAll(client, input, positions) {
  if (!positions.length) return [];
  return withDocument(client, input, async (c) => {
    const out = [];
    for (const position of positions) {
      out.push(outcome(await c.request('textDocument/hover', { textDocument: { uri: input.uri }, position })));
    }
    return out;
  });
}

export default {
  name: 'hover',
  perFile: true,
  concurrency: 8,
  settings: schemaStoreSettings,
  requestHandlers: schemaStoreRequestHandlers,
  setup: schemaStoreSetup,
  async run(ctx, input) {
    const positions = hoverPositions(input.rel, input.text);
    const altClient = await variantClient(ctx, 'no-source-no-anchor', {
      yaml: { hoverSchemaSource: false, hoverAnchor: false },
      requestHandlers: schemaStoreRequestHandlers(ctx),
      setup: (c) => schemaStoreSetup({ ...ctx, client: c }),
    });
    const [def, alt] = await Promise.all([askAll(ctx.client, input, positions), askAll(altClient, input, positions)]);
    return {
      positions,
      default: compact(ctx, def),
      noSourceNoAnchor: JSON.stringify(alt) === JSON.stringify(def) ? 'same-as-default' : compact(ctx, alt),
    };
  },
};
