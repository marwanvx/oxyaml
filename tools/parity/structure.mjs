// Shared helpers of the structure categories (symbols, folding, selection). Not a category itself.
import crypto from 'node:crypto';
import { normalize } from './normalize.mjs';
import { defaultSettings } from '../lsp/client.mjs';
import { vscodeCapabilities } from '../lsp/capabilities.mjs';

const READABLE_MAX_BYTES = 200_000; // outside set full a result stays readable up to this size (a few workflow files give 5 MB)
export const LIMIT_WAIT_MS = 10000; // yls sends yaml/resultLimitReached 2000 ms after the first exceeded feature; 4.5 s missed it on loaded 4-vCPU CI runners

/**
 * A second, initialized server for a variant of the client (capabilities and/or settings). Cached in ctx.state by key;
 * the runner kills it at the end (ctx.extraClients). Variants exist because yls reads these once, not per request.
 */
export function variantClient(ctx, key, { caps = (c) => c, yaml = {}, requestHandlers, setup } = {}) {
  const st = (ctx.state ??= {});
  st.clients ??= new Map();
  if (!st.clients.has(key)) {
    st.clients.set(key, (async () => {
      const base = ctx.settings ?? defaultSettings();
      const settings = { ...base, yaml: { ...base.yaml, ...yaml } };
      const client = ctx.spawn(settings, requestHandlers);
      ctx.extraClients.push(client);
      await client.request('initialize', { processId: process.pid, rootUri: null, capabilities: caps(vscodeCapabilities()), initializationOptions: ctx.initializationOptions });
      client.notify('initialized', {});
      // settingsHandlers.ts sends this after applying the pulled settings. Requests sent
      // before it can still run with the default limits on a busy runner.
      client.notify('yaml/supportSchemaSelection');
      client.notify('workspace/didChangeConfiguration', { settings });
      const applied = await client.waitNotification('yaml/schema/store/initialized', () => true, { timeoutMs: 10000 });
      if (applied == null) throw new Error('timed out waiting for settings on variant ' + key);
      await setup?.(client);
      return client;
    })());
  }
  return st.clients.get(key);
}

/**
 * Set full has ~4000 files and the full results are hundreds of MB, so there a result is recorded as a digest string
 * "n=<top-level items> b=<bytes> sha256=<hex>" of its normalized JSON (same normalization as the recordings, so it is machine independent).
 * Sets smoke, broken and unicode (set all) keep readable results, except a result over 200 kB of JSON (digest too). Errors and null stay as they are.
 * To see a difference in a full file, run the same category live on a set that contains it or call the server by hand.
 */
export function compact(ctx, v) {
  if (v == null || typeof v !== 'object' || v.error) return v;
  const json = JSON.stringify(normalize(v, { corpusRoot: ctx.corpusRoot }));
  if (ctx.set !== 'full' && json.length <= READABLE_MAX_BYTES) return v;
  return 'n=' + (Array.isArray(v) ? v.length : Object.keys(v).length) + ' b=' + json.length + ' sha256=' + crypto.createHash('sha256').update(json).digest('hex');
}

/** A response as a recordable value: the result (null stays null) or the error code and message. */
export const outcome = (res) => (res.error ? { error: { code: res.error.code, message: res.error.message } } : res.result);

/** Opens the document, runs fn(client), closes it. */
export async function withDocument(client, input, fn) {
  client.notify('textDocument/didOpen', { textDocument: { uri: input.uri, languageId: 'yaml', version: 1, text: input.text } });
  try {
    return await fn(client);
  } finally {
    client.notify('textDocument/didClose', { textDocument: { uri: input.uri } });
  }
}

/**
 * One limited request (the notification carries only the file's basename, so it is matched by text, one notification to one waiter: two
 * files with the same basename get the same text, which is the same answer; a notification that no waiter expected is not noticed):
 *  opens the document on a client whose limit is small, sends the request, and, when the caller knows the
 * limit is exceeded (expectLimit), waits for the yaml/resultLimitReached of this file. Records { result, limitReached },
 * limitReached = the notification text or null. result is the string "same-as-unlimited" when it equals unlimited
 * (keeps the recordings small and still fails a candidate that truncates wrongly).
 * Not waiting when the limit is not exceeded keeps a full run at a few minutes (the wait is 2 s per exceeding file); a candidate
 * that sends the notification without exceeding the limit is therefore not caught here.
 */
export async function limitedRequest(ctx, client, input, method, params, { unlimited, expectLimit }) {
  // yls's notification names only the basename (it keys warnings per URI), so files sharing a basename in flight at
  // once could take each other's notification. Each limited run opens its file under a unique basename instead and
  // maps the text back; symbols and folding do not depend on the file name.
  const base = input.rel.split('/').pop();
  const unique = crypto.createHash('sha256').update(input.rel).digest('hex').slice(0, 12) + '-' + base;
  const uri = input.uri.slice(0, input.uri.lastIndexOf('/') + 1) + encodeURIComponent(unique);
  const doc = { ...input, uri };
  params = { ...params, textDocument: { ...params.textDocument, uri } };
  return withDocument(client, doc, async () => {
    const since = client.notifications.length;
    const res = await client.request(method, params);
    const result = JSON.parse(JSON.stringify(outcome(res) ?? null).split(JSON.stringify(uri).slice(1, -1)).join(JSON.stringify(input.uri).slice(1, -1)));
    const note = await client.waitNotification('yaml/resultLimitReached', (p) => { const s = Array.isArray(p) ? p[0] : p; return typeof s === 'string' && s.startsWith(unique + ': '); }, { since, timeoutMs: expectLimit ? LIMIT_WAIT_MS : 0, claim: true });
    const text = (s) => (typeof s === 'string' && s.startsWith(unique + ': ') ? base + s.slice(unique.length) : s);
    const limitReached = note == null ? note : Array.isArray(note) ? note.map(text) : text(note);
    return { result: JSON.stringify(result) === JSON.stringify(unlimited) ? 'same-as-unlimited' : compact(ctx, result), limitReached };
  });
}
