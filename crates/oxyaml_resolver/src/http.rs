//! HTTP fetches use a disk cache to support offline validation.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use oxyaml_settings::HttpSettings;
use ureq::config::Config;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::{Agent, Proxy};
use url::Url;

use crate::paths::open_regular_file;

// shortcut: 20 s total request timeout, make it configurable if legitimate downloads exhaust it.
const TIMEOUT: Duration = Duration::from_secs(20);
// shortcut: read at most 64 MiB per response, stream content if a supported catalog exceeds this cap.
pub(crate) const MAX_BODY: u64 = 64 * 1024 * 1024;
// shortcut: at most five redirects, revisit if a supported host needs a longer chain.
const MAX_REDIRECTS: u32 = 5;
/// `MAX_RETRIES`, `BASE_RETRY_DELAY_MS`, `MAX_RETRY_DELAY_MS` of `schemaRequestHandler.js`.
const MAX_RETRIES: u32 = 2;
const BASE_DELAY_MS: u64 = 200;
const MAX_DELAY_MS: u64 = 1000;
const BATCH_CACHE_TTL: Duration = Duration::from_hours(1);

/// An HTTP client with its disk cache.
pub struct Http {
    agent: Agent,
    /// "host:port" of the proxy: what a failed connection names.
    proxy_addr: Option<String>,
    // shortcut: cached bodies have no eviction, add a disk budget when cache growth is a problem.
    cache: Option<PathBuf>,
    batch_cache: bool,
}

impl Http {
    /// `cache` is the directory for cached bodies; [`Http::cache_dir`] is the user's.
    #[must_use]
    pub fn new(config: &HttpSettings, cache: Option<PathBuf>) -> Self {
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
            .disable_verification(!config.proxy_strict_ssl)
            .build();
        let agent: Agent = Config::builder()
            .proxy(proxy)
            .tls_config(tls)
            .http_status_as_error(false)
            .max_redirects(MAX_REDIRECTS)
            .timeout_global(Some(TIMEOUT))
            .user_agent(concat!("oxyaml/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Self {
            agent,
            proxy_addr,
            cache,
            batch_cache: false,
        }
    }

    /// An HTTP client for `oxyaml check` that uses fresh disk entries before making requests.
    #[must_use]
    pub fn for_batch(config: &HttpSettings, cache: Option<PathBuf>) -> Self {
        Self {
            batch_cache: true,
            ..Self::new(config, cache)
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

    /// The body of `url` (the schema store catalog, a schema, a CRD). Batch checks use fresh cache
    /// entries first. Both modes fall back to the cache when a request fails.
    ///
    /// # Errors
    /// The message yls shows for a failed `xhr` when nothing is cached.
    pub fn fetch(&self, url: &str) -> Result<String, String> {
        self.fetch_until(url, None)
    }

    pub(crate) fn fetch_until(
        &self,
        url: &str,
        deadline: Option<Instant>,
    ) -> Result<String, String> {
        let path = self.cache_path(url);
        if self.batch_cache
            && let Some(path) = path.as_deref()
            && let Some(body) = read_batch_cache(path, url, Some(BATCH_CACHE_TTL))
        {
            return Ok(body);
        }
        match self.get(url, deadline) {
            Ok(body) => {
                if let Some(path) = path {
                    // a cache that cannot be written only costs offline use
                    let _ = write_cache(&path, url, &body);
                }
                Ok(body)
            }
            Err(message) => path
                .and_then(|path| {
                    if self.batch_cache {
                        read_batch_cache(&path, url, None)
                    } else {
                        cache_body(fs::read_to_string(path).ok()?, url)
                    }
                })
                .ok_or(message),
        }
    }

    fn cache_path(&self, url: &str) -> Option<PathBuf> {
        // FNV-1a: stable across Rust versions, unlike DefaultHasher.
        let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
        // Keep URL-tagged entries separate from the old URL-less files.
        Some(self.cache.as_ref()?.join(format!("{hash:016x}.cache")))
    }

    /// `requestSchemaWithRetry` (`schemaRequestHandler.js`).
    fn get(&self, url: &str, deadline: Option<Instant>) -> Result<String, String> {
        let mut attempt = 0;
        loop {
            let timeout = deadline.map_or(TIMEOUT, |at| {
                TIMEOUT.min(at.saturating_duration_since(Instant::now()))
            });
            if timeout.is_zero() {
                return Err("schema resolution deadline exceeded".into());
            }
            let (status, retry_after, text) = self.once(url, timeout)?;
            if (200..300).contains(&status) {
                return Ok(text);
            }
            if attempt < MAX_RETRIES && matches!(status, 429 | 502..=504) {
                let delay = Duration::from_millis(
                    retry_after
                        .unwrap_or_else(|| backoff(attempt))
                        .min(MAX_DELAY_MS),
                );
                if deadline.is_some_and(|at| delay >= at.saturating_duration_since(Instant::now()))
                {
                    return Err("schema resolution deadline exceeded".into());
                }
                sleep(delay);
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

    /// `xhr` (`request-light`).
    fn once(&self, url: &str, timeout: Duration) -> Result<(u16, Option<u64>, String), String> {
        // yls reports the underlying Node error's message when a connection fails.
        let mut response = self
            .agent
            .get(url)
            .config()
            .timeout_global(Some(timeout))
            .build()
            .call()
            .map_err(|e| self.node_message(&e, url))?;
        let status = response.status().as_u16();
        // shortcut: only numeric Retry-After, support HTTP dates if a schema host requires them.
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<f64>().ok())
            .and_then(|s| Duration::try_from_secs_f64(s).ok())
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

    /// shortcut: only connection-refused and DNS errors match Node's wording, translate other failures as parity cases appear.
    fn node_message(&self, error: &ureq::Error, url: &str) -> String {
        let address = self.proxy_addr.clone().unwrap_or_else(|| {
            Url::parse(url)
                .ok()
                .as_ref()
                .and_then(host_and_port)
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

fn read_batch_cache(path: &Path, url: &str, max_age: Option<Duration>) -> Option<String> {
    let max_len = MAX_BODY + url.len() as u64 + 1;
    let (file, metadata) = open_regular_file(path, max_len)?;
    if let Some(max_age) = max_age
        && metadata.modified().ok()?.elapsed().ok()? >= max_age
    {
        return None;
    }
    let mut text = String::new();
    file.take(max_len + 1).read_to_string(&mut text).ok()?;
    if text.len() as u64 > max_len {
        return None;
    }
    cache_body(text, url)
}

fn cache_body(mut text: String, url: &str) -> Option<String> {
    if text.split_once('\n')?.0 != url {
        return None;
    }
    text.drain(..=url.len());
    Some(text)
}

fn write_cache(path: &Path, url: &str, body: &str) -> io::Result<()> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension(format!(
        "{}-{}.tmp",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = File::create_new(&temp)?;
    let written = writeln!(file, "{url}").and_then(|()| file.write_all(body.as_bytes()));
    drop(file);
    let result = written.and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn host_and_port(url: &Url) -> Option<String> {
    Some(format!(
        "{}:{}",
        url.host_str()?,
        url.port_or_known_default()?
    ))
}

fn backoff(attempt: u32) -> u64 {
    let jitter = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::from(d.subsec_nanos()) % BASE_DELAY_MS);
    BASE_DELAY_MS * (1 << attempt) + jitter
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
