// Category "diagnostics": open each file (languageId yaml, version 1), wait for the push
// textDocument/publishDiagnostics of that URI, close it. Per file, schema store off (defaultSettings),
// no yaml.schemas: only modeline schemas (local files in the corpus) apply.
// Push model on both sides: the client does not advertise pull diagnostics (DIFFERENCES entry 2 does not apply).
// yls sends no version and validates 200 ms after the open (validationDelayMs), so the first publish for the
// URI after didOpen is the answer. No answer in time is recorded as { timeout: true }, never skipped.
// After CONSECUTIVE_TIMEOUTS timeouts in a row on a replayed candidate the rest of the files get
// { timeout: true, skipped: true } at once (a server without diagnostics would otherwise cost one timeout per file).
import { withDocument } from '../structure.mjs';

const TIMEOUT_MS = Number(process.env.PARITY_DIAGNOSTICS_TIMEOUT_MS) || 30000;
const REPLAY_TIMEOUT_MS = Number(process.env.PARITY_DIAGNOSTICS_TIMEOUT_MS) || 10000;
const CONSECUTIVE_TIMEOUTS = 2;

export async function withPublishedDiagnostics(ctx, client, input, run) {
  const timeoutMs = ctx.mode === 'replay' ? REPLAY_TIMEOUT_MS : TIMEOUT_MS;
  const logsBefore = client.logs.length;
  const published = client.diagnostics(input.uri, 1, { timeoutMs });
  return withDocument(client, input, async () => {
    const msg = await published;
    // Network guard: a schema that needs http(s) would make results depend on the network.
    const net = client.logs.slice(logsBefore).filter((l) => /https?:\/\//.test(l.message ?? ''));
    if (net.length) console.error('warning: network-looking log for ' + input.rel + ': ' + net[0].message.slice(0, 200));
    return msg ? run(msg.params.diagnostics) : { timeout: true };
  });
}

export default {
  name: 'diagnostics',
  perFile: true,
  concurrency: 16, // files in flight on one server: results do not depend on other open documents
  capabilities(caps) {
    delete caps.textDocument.diagnostic;
    delete caps.workspace.diagnostics;
    return caps;
  },
  async run(ctx, input) {
    const st = (ctx.state ??= { timeouts: 0 });
    if (ctx.mode !== 'record' && st.timeouts >= CONSECUTIVE_TIMEOUTS) return { timeout: true, skipped: true };
    const result = await withPublishedDiagnostics(ctx, ctx.client, input, (diagnostics) => ({ diagnostics }));
    st.timeouts = result.timeout ? st.timeouts + 1 : 0;
    return result;
  },
};
