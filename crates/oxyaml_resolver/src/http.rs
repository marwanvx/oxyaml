//! http(s) content of a URL: `request-light`'s `xhr` and `schemaRequestHandler.js`'s retries, with a disk cache yls does not have.
//!
//! Every fetch asks the network and, on success, rewrites the cached copy; a failed fetch gives the cached copy when
//! there is one and the error message yls would show otherwise. Blocking: callers are the diagnostics workers.

use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ureq::config::Config;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::{Agent, Proxy};

/// Whole request, redirects included. yls sets none (a stuck server blocks it); a worker must not wait forever.
const TIMEOUT: Duration = Duration::from_secs(20);
/// Largest body read (ureq's own default is 10 MB; some catalogs and bundled schemas are bigger).
const MAX_BODY: u64 = 64 * 1024 * 1024;
/// `MAX_RETRIES`, `BASE_RETRY_DELAY_MS`, `MAX_RETRY_DELAY_MS` of `schemaRequestHandler.js`.
const MAX_RETRIES: u32 = 2;
const BASE_DELAY_MS: u64 = 200;
const MAX_DELAY_MS: u64 = 1000;

/// `http.proxy` and `http.proxyStrictSSL`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HttpConfig {
    pub proxy: String,
    pub strict_ssl: bool,
}

/// An HTTP client with its disk cache.
pub struct Http {
    agent: Agent,
    /// "host:port" of the proxy: what a failed connection names.
    proxy_addr: Option<String>,
    cache: Option<PathBuf>,
}

impl Http {
    /// `cache` is the directory for cached bodies; [`Http::cache_dir`] is the user's.
    #[must_use]
    pub fn new(config: &HttpConfig, cache: Option<PathBuf>) -> Self {
        // yls's agent: the setting when it is an http(s) URL, else none at all; no setting means the environment's
        // *_PROXY variables, which ureq reads by itself.
        let proxy = match config.proxy.as_str() {
            "" => Proxy::try_from_env(),
            p if p.starts_with("http:") || p.starts_with("https:") => Proxy::new(p).ok(),
            _ => None,
        };
        let proxy_addr = proxy.as_ref().map(|p| format!("{}:{}", p.host(), p.port()));
        let tls = TlsConfig::builder()
            .root_certs(RootCerts::PlatformVerifier)
            .disable_verification(!config.strict_ssl)
            .build();
        let agent: Agent = Config::builder()
            .proxy(proxy)
            .tls_config(tls)
            .http_status_as_error(false)
            .max_redirects(5)
            .timeout_global(Some(TIMEOUT))
            .user_agent(concat!("oxyaml/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Self {
            agent,
            proxy_addr,
            cache,
        }
    }

    /// The OS cache directory for oxyaml's downloads (`~/.cache/oxyaml/http` on Linux).
    #[must_use]
    pub fn cache_dir() -> Option<PathBuf> {
        use etcetera::BaseStrategy;
        Some(
            etcetera::choose_base_strategy()
                .ok()?
                .cache_dir()
                .join("oxyaml")
                .join("http"),
        )
    }

    /// The body of `url` (the schema store catalog, a schema, a CRD): fresh when the network answers, else the
    /// copy cached by an earlier fetch.
    ///
    /// # Errors
    /// The message yls shows for a failed `xhr` when nothing is cached.
    pub fn fetch(&self, url: &str) -> Result<String, String> {
        match self.get(url) {
            Ok(body) => {
                if let Some(path) = self.cache_path(url) {
                    // a cache that cannot be written only costs offline use
                    let _ = path.parent().map(std::fs::create_dir_all);
                    let _ = std::fs::write(path, &body);
                }
                Ok(body)
            }
            Err(message) => self
                .cache_path(url)
                .and_then(|path| std::fs::read_to_string(path).ok())
                .ok_or(message),
        }
    }

    fn cache_path(&self, url: &str) -> Option<PathBuf> {
        // FNV-1a: stable across Rust versions, unlike DefaultHasher.
        let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
        Some(self.cache.as_ref()?.join(format!("{hash:016x}")))
    }

    /// `requestSchemaWithRetry` and the error text of `schemaRequestHandler`, without the cache.
    fn get(&self, url: &str) -> Result<String, String> {
        let mut attempt = 0;
        loop {
            let (status, retry_after, text) = self.once(url)?;
            if (200..300).contains(&status) {
                return Ok(text);
            }
            if attempt < MAX_RETRIES && matches!(status, 429 | 502..=504) {
                let delay = retry_after
                    .unwrap_or_else(|| backoff(attempt))
                    .min(MAX_DELAY_MS);
                sleep(Duration::from_millis(delay));
                attempt += 1;
                continue;
            }
            // `error.responseText || getErrorStatusDescription(status) || error.toString()`
            return Err(if text.is_empty() {
                status_description(status)
            } else {
                text
            });
        }
    }

    /// One request: status, `Retry-After` in ms, body. Connection errors are request-light's text.
    fn once(&self, url: &str) -> Result<(u16, Option<u64>, String), String> {
        // request-light's "Unable to connect" text is not what yls shows: the Node error's message is.
        let mut response = self
            .agent
            .get(url)
            .call()
            .map_err(|e| self.node_message(&e, url))?;
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<f64>().ok())
            .and_then(|s| Duration::try_from_secs_f64(s).ok())
            // shortcut: the HTTP-date form of Retry-After falls back to the backoff
            .and_then(|d| u64::try_from(d.as_millis()).ok());
        let text = response
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .lossy_utf8(true)
            .read_to_string()
            .map_err(|e| self.node_message(&e, url))?;
        Ok((status, retry_after, text))
    }
}

fn backoff(attempt: u32) -> u64 {
    let jitter = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::from(d.subsec_nanos()) % BASE_DELAY_MS);
    BASE_DELAY_MS * (1 << attempt) + jitter
}

impl Http {
    /// The `Error.message` Node gives for the failure, for the cases it has a fixed text for; the address is the one
    /// connected to (the proxy's when there is one).
    fn node_message(&self, error: &ureq::Error, url: &str) -> String {
        let address = self.proxy_addr.clone().unwrap_or_else(|| {
            url::Url::parse(url)
                .ok()
                .and_then(|u| Some(format!("{}:{}", u.host_str()?, u.port_or_known_default()?)))
                .unwrap_or_default()
        });
        match error {
            ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                format!("connect ECONNREFUSED {address}")
            }
            ureq::Error::HostNotFound => enotfound(&address),
            // std's resolver failure; ureq does not give it its own variant
            ureq::Error::Io(e) if e.to_string().contains("failed to lookup address") => {
                enotfound(&address)
            }
            other => other.to_string(),
        }
    }
}

fn enotfound(address: &str) -> String {
    format!(
        "getaddrinfo ENOTFOUND {}",
        address.rsplit_once(':').map_or("", |(host, _)| host)
    )
}

/// `getErrorStatusDescription` of request-light; `error.toString()` of its plain object below 400.
fn status_description(status: u16) -> String {
    match status {
        400 => "Bad request. The request cannot be fulfilled due to bad syntax.".into(),
        401 => "Unauthorized. The server is refusing to respond.".into(),
        403 => "Forbidden. The server is refusing to respond.".into(),
        404 => "Not Found. The requested location could not be found.".into(),
        405 => "Method not allowed. A request was made using a request method not supported by that location.".into(),
        406 => "Not Acceptable. The server can only generate a response that is not accepted by the client.".into(),
        407 => "Proxy Authentication Required. The client must first authenticate itself with the proxy.".into(),
        408 => "Request Timeout. The server timed out waiting for the request.".into(),
        409 => "Conflict. The request could not be completed because of a conflict in the request.".into(),
        410 => "Gone. The requested page is no longer available.".into(),
        411 => "Length Required. The \"Content-Length\" is not defined.".into(),
        412 => "Precondition Failed. The precondition given in the request evaluated to false by the server.".into(),
        413 => "Request Entity Too Large. The server will not accept the request, because the request entity is too large.".into(),
        414 => "Request-URI Too Long. The server will not accept the request, because the URL is too long.".into(),
        415 => "Unsupported Media Type. The server will not accept the request, because the media type is not supported.".into(),
        500 => "Internal Server Error.".into(),
        501 => "Not Implemented. The server either does not recognize the request method, or it lacks the ability to fulfill the request.".into(),
        503 => "Service Unavailable. The server is currently unavailable (overloaded or down).".into(),
        s if s >= 400 => format!("HTTP status code {s}"),
        _ => "[object Object]".into(),
    }
}
