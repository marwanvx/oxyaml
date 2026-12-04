//! http(s) loading against a local server: bodies, yls's error texts (taken from running yls against the same
//! server), the disk cache, and the proxy setting.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use oxyaml_resolver::{Http, Loader, SchemaId};
use oxyaml_schema::{SchemaLoader, Section, Val, resolve_schema};
use oxyaml_settings::HttpSettings;

#[cfg(unix)]
fn test_timeout() -> Duration {
    let secs = std::env::var("OXYAML_TEST_TIMEOUT_SECS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(60);
    Duration::from_secs(secs)
}

/// Answers each connection with the next canned response; sends every request head to the channel.
fn serve(responses: Vec<&'static str>) -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let address = listener.local_addr().expect("address").to_string();
    let (sender, requests) = channel();
    thread::spawn(move || {
        for response in responses {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let _ = sender.send(read_head(&mut stream));
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (address, requests)
}

fn read_head(stream: &mut TcpStream) -> String {
    let mut head = Vec::new();
    let mut byte = [0_u8];
    while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
        head.push(byte[0]);
    }
    String::from_utf8_lossy(&head).into_owned()
}

fn ok(body: &str) -> &'static str {
    Box::leak(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_boxed_str(),
    )
}

fn cache_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oxyaml-http-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn cache_entry(dir: &Path) -> PathBuf {
    std::fs::read_dir(dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
}

fn test_settings() -> HttpSettings {
    HttpSettings {
        proxy: String::new(),
        proxy_strict_ssl: true,
    }
}

fn client(cache: Option<PathBuf>) -> Http {
    Http::new(&test_settings(), cache)
}

fn batch_client(cache: PathBuf) -> Http {
    Http::for_batch(&test_settings(), Some(cache))
}

#[test]
fn fetches_a_body_and_sends_a_user_agent() {
    let (address, requests) = serve(vec![ok("{\"type\":\"object\"}")]);
    let body = client(None)
        .fetch(&format!("http://{address}/s.json"))
        .expect("body");
    assert_eq!(body, "{\"type\":\"object\"}");
    let head = requests.recv().expect("request");
    assert!(head.starts_with("GET /s.json HTTP/1.1"), "{head}");
    assert!(
        head.to_ascii_lowercase().contains("user-agent: oxyaml/"),
        "{head}"
    );
}

#[test]
fn error_texts_are_the_ones_yls_shows() {
    // each text: yls (yaml-language-server pinned in tools/oracle) against the same kind of server
    let (address, _requests) = serve(vec![
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        "HTTP/1.1 404 Not Found\r\nContent-Length: 11\r\nConnection: close\r\n\r\ncustom body",
        "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        "HTTP/1.1 418 I'm a teapot\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        "HTTP/1.1 304 Not Modified\r\nConnection: close\r\n\r\n",
    ]);
    let http = client(None);
    let get = |path: &str| {
        http.fetch(&format!("http://{address}/{path}"))
            .expect_err("fails")
    };
    assert_eq!(
        get("a"),
        "Not Found. The requested location could not be found."
    );
    assert_eq!(get("b"), "custom body");
    assert_eq!(get("c"), "Internal Server Error.");
    assert_eq!(get("d"), "HTTP status code 418");
    assert_eq!(get("e"), "[object Object]");
}

#[test]
fn refused_connection_names_the_address() {
    let port = TcpListener::bind("127.0.0.1:0")
        .expect("bind")
        .local_addr()
        .expect("address")
        .port();
    // the listener is dropped: nothing listens on the port
    assert_eq!(
        client(None)
            .fetch(&format!("http://127.0.0.1:{port}/s.json"))
            .expect_err("refused"),
        format!("connect ECONNREFUSED 127.0.0.1:{port}")
    );
}

#[test]
fn a_redirect_is_followed_and_a_503_is_retried() {
    let (address, _requests) = serve(vec![
        "HTTP/1.1 503 Service Unavailable\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        "HTTP/1.1 302 Found\r\nLocation: /real\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        ok("done"),
    ]);
    assert_eq!(
        client(None)
            .fetch(&format!("http://{address}/s"))
            .expect("body"),
        "done"
    );
}

#[test]
fn offline_uses_the_cached_copy_and_a_fresh_fetch_replaces_it() {
    let cache = cache_dir("offline");
    let (address, _requests) = serve(vec![ok("one"), ok("two")]);
    let url = format!("http://{address}/s.json");
    let http = client(Some(cache.clone()));
    assert_eq!(http.fetch(&url).expect("first"), "one");
    assert_eq!(http.fetch(&url).expect("fresh again"), "two");
    // the server has answered twice and is gone now
    assert_eq!(http.fetch(&url).expect("cached"), "two");
    // another URL has no cached copy and keeps the error
    assert!(http.fetch(&format!("http://{address}/other")).is_err());
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn batch_uses_a_fresh_custom_meta_schema_without_a_request() {
    let cache = cache_dir("batch-fresh-meta-schema");
    let (address, requests) = serve(vec![
        ok(r#"{"$schema":"https://json-schema.org/draft-07/schema"}"#),
        ok(r#"{"$schema":"https://json-schema.org/draft/2020-12/schema"}"#),
    ]);
    let url = format!("http://{address}/meta.json");
    client(Some(cache.clone())).fetch(&url).unwrap();
    assert!(requests.recv().is_ok());

    let path = cache.join("schema.json");
    std::fs::write(&path, format!(r#"{{"$schema":"{url}","type":"object"}}"#)).unwrap();
    let loader = Loader::new(None, Arc::new(batch_client(cache.clone())));
    let id = SchemaId::new(url::Url::from_file_path(path).unwrap().as_str());
    let resolved = resolve_schema(&loader, &id).unwrap();
    assert!(
        requests.try_recv().is_err(),
        "fresh meta-schema made a request"
    );
    assert!(resolved.errors.is_empty(), "{:?}", resolved.errors);
    let Some(Section::Schema(root)) = resolved.schema.root_section() else {
        panic!("expected a schema object");
    };
    assert_eq!(
        resolved.schema.node(root).get("_schemaDraft"),
        Some(&Val::Num(7_u8.into()))
    );
    std::fs::remove_dir_all(cache).unwrap();
}

#[test]
fn batch_refreshes_stale_entries_and_preserves_their_age_when_offline() {
    let cache = cache_dir("batch-stale");
    let (address, _requests) = serve(vec![ok("first"), ok("second")]);
    let url = format!("http://{address}/s.json");
    let http = batch_client(cache.clone());
    assert_eq!(http.fetch(&url).unwrap(), "first");
    let entry = cache_entry(&cache);
    let age_entry = || {
        let file = std::fs::File::options().write(true).open(&entry).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_hours(2))
            .unwrap();
        file.metadata().unwrap().modified().unwrap()
    };

    let stale = age_entry();
    assert_eq!(http.fetch(&url).unwrap(), "second");
    assert!(entry.metadata().unwrap().modified().unwrap() > stale);

    let stale = age_entry();
    assert_eq!(http.fetch(&url).unwrap(), "second");
    assert_eq!(entry.metadata().unwrap().modified().unwrap(), stale);
    std::fs::remove_dir_all(cache).unwrap();
}

#[test]
fn batch_ignores_oversized_cache_entries() {
    let cache = cache_dir("batch-oversized");
    let (address, _requests) = serve(vec![ok("first"), ok("second")]);
    let url = format!("http://{address}/s.json");
    let http = batch_client(cache.clone());
    assert_eq!(http.fetch(&url).unwrap(), "first");
    std::fs::File::options()
        .write(true)
        .open(cache_entry(&cache))
        .unwrap()
        .set_len(64 * 1024 * 1024 + url.len() as u64 + 2)
        .unwrap();

    let result = http.fetch(&url).unwrap();
    std::fs::remove_dir_all(cache).unwrap();
    assert!(result == "second", "accepted an oversized cache entry");
}

#[cfg(unix)]
#[test]
fn batch_ignores_fifo_cache_entries() {
    let cache = cache_dir("batch-fifo");
    let (address, _requests) = serve(vec![ok("first"), ok("second")]);
    let url = format!("http://{address}/s.json");
    let http = batch_client(cache.clone());
    assert_eq!(http.fetch(&url).unwrap(), "first");
    let entry = cache_entry(&cache);
    std::fs::remove_file(&entry).unwrap();
    assert!(
        std::process::Command::new("mkfifo")
            .arg(entry)
            .status()
            .unwrap()
            .success()
    );

    let (send, receive) = channel();
    thread::spawn(move || {
        let _ = send.send(http.fetch(&url));
    });
    let result = receive.recv_timeout(test_timeout());
    std::fs::remove_dir_all(cache).unwrap();
    assert_eq!(
        result.expect("cache FIFO blocked the request").unwrap(),
        "second"
    );
}

#[test]
fn offline_does_not_use_a_cache_entry_for_a_different_url() {
    let cache = cache_dir("url");
    let (address, requests) = serve(vec![ok("original")]);
    let url = format!("http://{address}/s.json");
    let http = client(Some(cache.clone()));
    assert_eq!(http.fetch(&url).unwrap(), "original");
    assert!(requests.recv().is_ok());
    let entry = cache_entry(&cache);
    let legacy = entry.with_extension("");
    if legacy != entry {
        std::fs::copy(&entry, legacy).unwrap();
    }
    std::fs::write(entry, format!("http://{address}/other\nother body")).unwrap();
    assert!(http.fetch(&url).is_err());
    assert!(batch_client(cache.clone()).fetch(&url).is_err());
    std::fs::remove_dir_all(cache).unwrap();
}

#[test]
fn cache_refresh_does_not_modify_an_open_copy() {
    let cache = cache_dir("replace");
    let (address, _requests) = serve(vec![ok("first body"), ok("second body")]);
    let url = format!("http://{address}/s.json");
    let http = client(Some(cache.clone()));
    assert_eq!(http.fetch(&url).unwrap(), "first body");
    let mut previous = std::fs::File::open(cache_entry(&cache)).unwrap();

    assert_eq!(http.fetch(&url).unwrap(), "second body");
    let mut contents = String::new();
    previous.read_to_string(&mut contents).unwrap();
    assert!(contents.ends_with("first body"), "{contents}");
    drop(previous);
    assert_eq!(http.fetch(&url).unwrap(), "second body");
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
    std::fs::remove_dir_all(cache).unwrap();
}

#[test]
fn http_schema_load_stops_at_the_resolution_deadline() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let id = SchemaId::new(&format!("http://{}/s.json", listener.local_addr().unwrap()));
    let (done_tx, done_rx) = channel::<()>();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        read_head(&mut stream);
        if let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
            done_rx.recv_timeout(Duration::from_secs(10))
        {
            let _ = stream.write_all(ok("{}").as_bytes());
        }
    });

    let loader = Loader::new(None, Arc::new(client(None)));
    let deadline = Instant::now() + Duration::from_millis(100);
    let result = loader.load_with_deadline(&id, deadline);
    drop(done_tx);
    assert!(
        result.is_err(),
        "response arrived after the deadline: {result:?}"
    );
}

#[test]
fn a_set_proxy_gets_the_request() {
    // ureq tunnels with CONNECT even for http targets (yls's agent forwards the absolute URI): a deviation
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let proxy = listener.local_addr().expect("address");
    let (sender, requests) = channel();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let _ = sender.send(read_head(&mut stream));
        let _ = stream.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n");
        let _ = sender.send(read_head(&mut stream));
        let _ = stream.write_all(ok("via proxy").as_bytes());
    });
    let http = Http::new(
        &HttpSettings {
            proxy: format!("http://{proxy}"),
            proxy_strict_ssl: true,
        },
        None,
    );
    assert_eq!(
        http.fetch("http://schemas.example.test/s.json")
            .expect("body"),
        "via proxy"
    );
    let connect = requests.recv().expect("connect");
    assert!(
        connect.starts_with("CONNECT schemas.example.test:80 HTTP/1.1"),
        "{connect}"
    );
    let get = requests.recv().expect("get");
    assert!(get.starts_with("GET /s.json HTTP/1.1"), "{get}");
}

#[test]
fn a_refused_proxy_is_what_the_error_names() {
    let port = TcpListener::bind("127.0.0.1:0")
        .expect("bind")
        .local_addr()
        .expect("address")
        .port();
    let http = Http::new(
        &HttpSettings {
            proxy: format!("http://127.0.0.1:{port}"),
            proxy_strict_ssl: true,
        },
        None,
    );
    assert_eq!(
        http.fetch("http://schemas.example.test/s.json")
            .expect_err("refused"),
        format!("connect ECONNREFUSED 127.0.0.1:{port}")
    );
}
