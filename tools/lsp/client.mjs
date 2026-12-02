// Shared LSP client for tools/bench and tools/parity: one place for framing, request/notify,
// server-to-client requests, diagnostics waiting, log collection, shutdown and peak RSS.
import { spawn } from 'node:child_process';
import fs from 'node:fs';

/** The yaml.* settings both tools send. Pass { schemas } to associate JSON schemas (bench does). */
export const defaultSettings = ({ schemas = {} } = {}) => ({
  yaml: { validate: true, completion: true, hover: true, schemaStore: { enable: false }, maxItemsComputed: 5000, schemas },
  http: { proxy: '', proxyStrictSSL: true },
  '[yaml]': {},
  editor: { tabSize: 2, insertSpaces: true },
});

const section = (settings, name) =>
  name ? name.split('.').reduce((o, k) => (o == null ? null : o[k] ?? null), settings) : settings;

export class LspClient {
  /** Spawns [command, ...args]. settings answers workspace/configuration; requestHandlers ({ method: async (params) => result }) answer other server requests (a throw is a JSON-RPC error). */
  constructor(command, { settings = defaultSettings(), cwd, sampleRss = true, requestHandlers = {} } = {}) {
    const [cmd, ...args] = command;
    this.settings = settings;
    this.requestHandlers = requestHandlers;
    this.logs = []; // window/logMessage params, in arrival order
    this.peakRssKb = 0;
    this.exitCode = undefined;
    this.stderr = '';
    this._buf = Buffer.alloc(0);
    this._nextId = 0;
    this._pending = new Map();
    this._diagWaiters = [];
    this.notifications = []; // other server notifications ({ method, params }), in arrival order
    this._noteWaiters = [];
    this._closed = false;
    this.server = spawn(cmd, args, { stdio: ['pipe', 'pipe', 'pipe'], cwd });
    this.exited = new Promise((resolve) => {
      this.server.on('close', (code, signal) => {
        this.exitCode = code ?? (signal ? 128 : null);
        this._closed = true;
        for (const p of this._pending.values()) p.reject(new Error('server exited (code ' + code + ')'));
        this._pending.clear();
        resolve(this.exitCode);
      });
    });
    this.server.on('error', (e) => {
      for (const p of this._pending.values()) p.reject(e);
      this._pending.clear();
    });
    this.server.stdin.on('error', () => {});
    this.server.stderr.on('data', (c) => { this.stderr = (this.stderr + c).slice(-8192); });
    this.server.stdout.on('data', (c) => this._onData(c));
    if (sampleRss && process.platform === 'linux') {
      this._sampler = setInterval(() => this._sampleRss(), 10);
    }
  }

  // VmHWM is the kernel's high-water mark of the resident set, so a short-lived peak between
  // samples is not missed; the interval only keeps the last value while the process is alive.
  _sampleRss() {
    try {
      const m = /VmHWM:\s+(\d+)/.exec(fs.readFileSync('/proc/' + this.server.pid + '/status', 'utf8'));
      if (m) this.peakRssKb = Math.max(this.peakRssKb, Number(m[1]));
    } catch {}
  }

  get peakRssMB() {
    if (process.platform !== 'linux') return null;
    this._sampleRss();
    return Number((this.peakRssKb / 1024).toFixed(1));
  }

  _send(msg) {
    if (this._closed) return;
    const s = JSON.stringify(msg);
    this.server.stdin.write('Content-Length: ' + Buffer.byteLength(s) + '\r\n\r\n' + s);
  }

  _onData(chunk) {
    this._buf = Buffer.concat([this._buf, chunk]);
    for (;;) {
      const h = this._buf.indexOf('\r\n\r\n');
      if (h < 0) return;
      const len = Number(/Content-Length: (\d+)/i.exec(this._buf.subarray(0, h).toString())[1]);
      if (this._buf.length < h + 4 + len) return;
      const msg = JSON.parse(this._buf.subarray(h + 4, h + 4 + len).toString());
      this._buf = this._buf.subarray(h + 4 + len);
      this._dispatch(msg);
    }
  }

  _dispatch(msg) {
    if (msg.id !== undefined && !msg.method) {
      this._pending.get(msg.id)?.resolve(msg);
      this._pending.delete(msg.id);
    } else if (msg.method === 'textDocument/publishDiagnostics') {
      for (let i = this._diagWaiters.length - 1; i >= 0; i--) {
        const w = this._diagWaiters[i];
        if (w.uri === msg.params.uri && (msg.params.version === undefined || msg.params.version === w.version)) {
          this._diagWaiters.splice(i, 1);
          w.resolve(msg);
        }
      }
    } else if (msg.method === 'window/logMessage') {
      this.logs.push(msg.params);
    } else if (msg.method && msg.id === undefined) {
      this.notifications.push({ method: msg.method, params: msg.params });
      for (let i = this._noteWaiters.length - 1; i >= 0; i--) {
        const w = this._noteWaiters[i];
        if (w.test(msg)) { this._noteWaiters.splice(i, 1); w.resolve(msg.params); if (w.claim) { this.notifications[this.notifications.length - 1].claimed = true; break; } }
      }
    } else if (msg.id !== undefined && msg.method) {
      // Server-to-client request. workspace/configuration is answered from settings; the rest
      // (client/registerCapability, window/workDoneProgress/create, ...) with null.
      const handler = this.requestHandlers[msg.method];
      if (handler) {
        Promise.resolve().then(() => handler(msg.params)).then(
          (result) => this._send({ jsonrpc: '2.0', id: msg.id, result: result ?? null }),
          (e) => this._send({ jsonrpc: '2.0', id: msg.id, error: { code: -32603, message: String(e?.message ?? e) } }));
        return;
      }
      const result =
        msg.method === 'workspace/configuration' ? msg.params.items.map((it) => section(this.settings, it.section)) : null;
      this._send({ jsonrpc: '2.0', id: msg.id, result });
    }
  }

  /** Resolves to the whole response message ({ result } or { error }). */
  request(method, params, { timeoutMs = 60000 } = {}) {
    return new Promise((resolve, reject) => {
      const id = ++this._nextId;
      const timer = setTimeout(() => {
        this._pending.delete(id);
        reject(new Error('timeout waiting for ' + method));
      }, timeoutMs);
      this._pending.set(id, {
        resolve: (m) => { clearTimeout(timer); resolve(m); },
        reject: (e) => { clearTimeout(timer); reject(e); },
      });
      this._send({ jsonrpc: '2.0', id, method, params });
    });
  }

  notify(method, params) {
    this._send({ jsonrpc: '2.0', method, params });
  }

  /**
   * Resolves with the publishDiagnostics message for uri and version (a publish without a version matches
   * any). Register before sending the change. With timeoutMs it resolves null when nothing arrived in time.
   */
  diagnostics(uri, version, { timeoutMs } = {}) {
    return new Promise((resolve) => {
      const w = { uri, version, resolve };
      if (timeoutMs) {
        w.resolve = (m) => { clearTimeout(timer); resolve(m); };
        var timer = setTimeout(() => {
          const i = this._diagWaiters.indexOf(w);
          if (i >= 0) this._diagWaiters.splice(i, 1);
          resolve(null);
        }, timeoutMs);
      }
      this._diagWaiters.push(w);
    });
  }

  /**
   * Resolves with the params of the first notification of `method` that satisfies `pred(params)`, looking at the ones
   * already received from index `since` of this.notifications on, then at new ones. null after timeoutMs.
   * With claim, a notification goes to one waiter only (equal notifications, such as the same text for two files, are matched one to one).
   */
  waitNotification(method, pred, { since = 0, timeoutMs = 5000, claim = false } = {}) {
    const old = this.notifications.slice(since).find((n) => !n.claimed && n.method === method && pred(n.params));
    if (old) { if (claim) old.claimed = true; return Promise.resolve(old.params); }
    return new Promise((resolve) => {
      const w = { claim, test: (m) => m.method === method && pred(m.params) };
      const timer = setTimeout(() => { const i = this._noteWaiters.indexOf(w); if (i >= 0) this._noteWaiters.splice(i, 1); resolve(null); }, timeoutMs);
      w.resolve = (p) => { clearTimeout(timer); resolve(p); };
      this._noteWaiters.push(w);
    });
  }

  /** shutdown request, exit notification, wait for the process. Resolves { shutdown, exitCode }. */
  async shutdown({ timeoutMs = 5000 } = {}) {
    const shutdown = await this.request('shutdown', undefined, { timeoutMs }).catch((e) => ({ error: { message: String(e.message) } }));
    this.notify('exit');
    const timer = setTimeout(() => this.server.kill('SIGKILL'), timeoutMs);
    const exitCode = await this.exited;
    clearTimeout(timer);
    this._stopSampler();
    return { shutdown, exitCode };
  }

  /** Kills the process without the shutdown handshake. */
  kill() {
    this._stopSampler();
    this.server.kill();
  }

  _stopSampler() {
    if (this._sampler) clearInterval(this._sampler);
    this._sampler = undefined;
  }
}
