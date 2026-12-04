// ETag handling and retry policy follow vscode-yaml's schema content loader. See the extension LICENSE.
import { createHash, randomUUID } from "node:crypto";
import { mkdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import * as path from "node:path";
import { Writable } from "node:stream";
import { pipeline } from "node:stream/promises";
import { setTimeout as sleep } from "node:timers/promises";
import { createUnzip } from "node:zlib";
// VS Code intercepts these module names to apply proxy and certificate settings.
import * as http from "http";
import * as https from "https";
import * as vscode from "vscode";
import { ResponseError } from "vscode-languageclient/node";

const MAX_BODY_BYTES = 64 * 1024 * 1024;
const REQUEST_TIMEOUT_MS = 7000;
const MAX_RETRIES = 2;
const MAX_REDIRECTS = 5;
const RETRYABLE_STATUSES = new Set([429, 502, 503, 504]);
const RETRYABLE_CONNECTION_ERRORS = new Set(["ECONNRESET", "ETIMEDOUT", "ECONNABORTED", "EPIPE", "EAI_AGAIN"]);
const REDIRECT_STATUSES = new Set([301, 302, 303, 307, 308]);

interface CachedSchema {
  uri: string;
  etag: string;
  body: string;
}

interface SchemaResponse {
  status: number;
  etag?: string;
  body: string;
}

/** The view and the server request share one cache entry for each HTTP resource. */
export class HttpSchemaCache {
  private readonly directory: string;
  private readonly pending = new Map<string, Promise<string>>();

  constructor(globalStoragePath: string, private readonly output: vscode.LogOutputChannel) {
    this.directory = path.join(globalStoragePath, "schemas_cache");
  }

  load(uri: string): Promise<string> {
    const url = new URL(uri);
    url.hash = "";
    const key = url.href;
    const pending = this.pending.get(key);
    if (pending) {
      return pending;
    }
    const request = this.loadOnce(url).finally(() => this.pending.delete(key));
    this.pending.set(key, request);
    return request;
  }

  private async loadOnce(url: URL): Promise<string> {
    const uri = url.href;
    const name = createHash("sha256").update(uri).digest("hex");
    const cachePath = path.join(this.directory, name);
    const cached = await this.readCache(cachePath, uri);
    const strictSSL = vscode.workspace.getConfiguration("http").get("proxyStrictSSL", true);
    try {
      let response = await requestSchema(url, strictSSL, cached?.etag);
      if (response.status === 304) {
        if (cached) {
          return cached.body;
        }
        response = await requestSchema(url, strictSSL);
        if (response.status === 304) {
          throw new ResponseError(304, http.STATUS_CODES[304] ?? "Not Modified");
        }
      }
      if (response.etag) {
        await this.writeCache(cachePath, { uri, etag: response.etag, body: response.body });
      }
      return response.body;
    } catch (error) {
      if (cached) {
        return cached.body;
      }
      throw error;
    }
  }

  private async readCache(cachePath: string, uri: string): Promise<CachedSchema | undefined> {
    try {
      const entry: Partial<CachedSchema> | null = JSON.parse(await readFile(cachePath, "utf8"));
      if (entry?.uri === uri && typeof entry.etag === "string" && typeof entry.body === "string") {
        return { uri, etag: entry.etag, body: entry.body };
      }
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "ENOENT") {
        this.output.warn(`Cannot read cached schema: ${String(error)}`);
      }
    }
    return undefined;
  }

  private async writeCache(cachePath: string, entry: CachedSchema): Promise<void> {
    const temporaryPath = `${cachePath}.${randomUUID()}.tmp`;
    try {
      await mkdir(this.directory, { recursive: true, mode: 0o700 });
      // Commit the body and its validator together across concurrent VS Code hosts.
      await writeFile(temporaryPath, JSON.stringify(entry), { mode: 0o600 });
      await rename(temporaryPath, cachePath);
    } catch (error) {
      this.output.warn(`Cannot cache schema: ${String(error)}`);
      await rm(temporaryPath, { force: true }).catch(() => undefined);
    }
  }
}

class HttpStatusError extends Error {
  constructor(readonly status: number, body: string, readonly retryAfter: string | undefined) {
    super(body || http.STATUS_CODES[status] || `HTTP ${status}`);
  }
}

async function requestSchema(url: URL, strictSSL: boolean, etag?: string): Promise<SchemaResponse> {
  const version = process.env.YAML_LANGUAGE_SERVER_VERSION || "unknown";
  const headers: http.OutgoingHttpHeaders = {
    "Accept-Encoding": "gzip, deflate",
    "User-Agent": `yaml-language-server/${version} (RedHat) node/${process.versions.node} (${process.platform})`,
  };
  if (etag) {
    headers["If-None-Match"] = etag;
  }

  for (let attempt = 0; ; attempt++) {
    const signal = AbortSignal.timeout(REQUEST_TIMEOUT_MS);
    try {
      return await requestOnce(url, { headers, signal, rejectUnauthorized: strictSSL });
    } catch (error) {
      const status = error instanceof HttpStatusError ? error : undefined;
      const code = (error as NodeJS.ErrnoException).code ?? "";
      const retryable = status
        ? RETRYABLE_STATUSES.has(status.status)
        : signal.aborted || RETRYABLE_CONNECTION_ERRORS.has(code);
      if (!retryable || attempt === MAX_RETRIES) {
        if (status) {
          throw new ResponseError(status.status, status.message);
        }
        const message = signal.aborted ? "Request timed out" : (error as Error).message;
        throw new ResponseError(0, message);
      }
      await sleep(retryDelay(attempt, status?.retryAfter));
    }
  }
}

function retryDelay(attempt: number, retryAfter?: string): number {
  if (retryAfter) {
    const seconds = Number(retryAfter);
    const delay = Number.isNaN(seconds) ? Date.parse(retryAfter) - Date.now() : seconds * 1000;
    if (Number.isFinite(delay) && (Number.isNaN(seconds) || delay >= 0)) {
      return Math.max(0, Math.min(1000, delay));
    }
  }
  return Math.min(1000, 200 * (2 ** attempt + Math.random()));
}

async function requestOnce(url: URL, options: https.RequestOptions): Promise<SchemaResponse> {
  for (let remaining = MAX_REDIRECTS; ; remaining--) {
    if (url.protocol !== "http:" && url.protocol !== "https:") {
      throw new Error(`Unsupported schema URL protocol: ${url.protocol}`);
    }
    const transport = url.protocol === "https:" ? https : http;
    const response = await new Promise<http.IncomingMessage>((resolve, reject) => {
      transport.get(url, options, resolve).once("error", reject);
    });
    const status = response.statusCode ?? 0;
    if (remaining > 0 && REDIRECT_STATUSES.has(status) && response.headers.location) {
      response.destroy();
      url = new URL(response.headers.location, url);
      continue;
    }
    if (status === 304) {
      response.resume();
      return { status, body: "" };
    }
    const body = await readBody(response);
    if (status < 200 || status >= 300) {
      throw new HttpStatusError(status, body, response.headers["retry-after"]);
    }
    return { status, etag: response.headers.etag, body };
  }
}

async function readBody(response: http.IncomingMessage): Promise<string> {
  const encoding = response.headers["content-encoding"];
  const decompressor = encoding === "gzip" || encoding === "deflate" ? [createUnzip()] : [];
  const buffers: Buffer[] = [];
  let bytes = 0;
  await pipeline([response, ...decompressor, new Writable({
    write(chunk: Buffer, _encoding, done) {
      bytes += chunk.length;
      if (bytes > MAX_BODY_BYTES) {
        done(new Error("Schema response exceeds 64 MiB."));
        return;
      }
      buffers.push(chunk);
      done();
    },
  })]);
  return Buffer.concat(buffers, bytes).toString("utf8");
}
