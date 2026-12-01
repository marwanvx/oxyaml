// Category "lifecycle": initialize / shutdown behaviour. Not per file: one input per scenario.
// Category module shape (see tools/parity/README.md):
//   { name, perFile, inputs?: string[], async run(ctx, input) -> JSON-serializable result }
// ctx = { spawn(), settings, initializationOptions, corpusRoot, client? }. perFile categories get
// a ready, initialized ctx.client from the runner; others call ctx.spawn() themselves.
import { vscodeCapabilities } from '../../lsp/capabilities.mjs';

const initParams = (ctx, capabilities) => ({
  processId: process.pid,
  clientInfo: { name: 'oxyaml-parity', version: '0' },
  rootUri: null,
  capabilities,
  initializationOptions: ctx.initializationOptions,
});

async function initializeScenario(ctx, capabilities) {
  const client = ctx.spawn();
  try {
    const res = await client.request('initialize', initParams(ctx, capabilities));
    client.notify('initialized', {});
    await client.shutdown();
    return res.error ? { error: res.error } : res.result;
  } finally {
    client.kill();
  }
}

const scenarios = {
  'initialize-vscode': (ctx) => initializeScenario(ctx, vscodeCapabilities()),
  'initialize-utf8-offered': (ctx) => initializeScenario(ctx, vscodeCapabilities({ positionEncodings: ['utf-8', 'utf-16'] })),
  async 'shutdown'(ctx) {
    const client = ctx.spawn();
    try {
      await client.request('initialize', initParams(ctx, vscodeCapabilities()));
      client.notify('initialized', {});
      const { shutdown, exitCode } = await client.shutdown();
      return { shutdownResponse: shutdown.error ? { error: shutdown.error } : { result: shutdown.result ?? null }, exitCode };
    } finally {
      client.kill();
    }
  },
};

export default {
  name: 'lifecycle',
  perFile: false,
  inputs: Object.keys(scenarios),
  run: (ctx, input) => scenarios[input](ctx),
};
