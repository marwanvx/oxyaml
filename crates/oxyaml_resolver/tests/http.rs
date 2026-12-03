//! http(s) loading against a local server: bodies, yls's error texts (taken from running yls against the same
//! server), the disk cache, and the proxy setting.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

use oxyaml_resolver::{Http, Loader, SchemaId};
use oxyaml_schema::SchemaLoader;
use oxyaml_settings::HttpSettings;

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

fn client(cache: Option<PathBuf>) -> Http {
    Http::new(
        &HttpSettings {
            proxy: String::new(),
            proxy_strict_ssl: true,
        },
        cache,
    )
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
fn offline_does_not_use_a_cache_entry_for_a_different_url() {
    let cache = cache_dir("url");
    let (address, requests) = serve(vec![ok("original")]);
    let url = format!("http://{address}/s.json");
    let http = client(Some(cache.clone()));
    assert_eq!(http.fetch(&url).unwrap(), "original");
    assert!(requests.recv().is_ok());
    let entry = std::fs::read_dir(&cache).unwrap().next().unwrap().unwrap();
    let legacy = entry.path().with_extension("");
    if legacy != entry.path() {
        std::fs::copy(entry.path(), legacy).unwrap();
    }
    std::fs::write(entry.path(), format!("http://{address}/other\nother body")).unwrap();
    assert!(http.fetch(&url).is_err());
    std::fs::remove_dir_all(cache).unwrap();
}

#[test]
fn cache_refresh_does_not_modify_an_open_copy() {
    let cache = cache_dir("replace");
    let (address, _requests) = serve(vec![ok("first body"), ok("second body")]);
    let url = format!("http://{address}/s.json");
    let http = client(Some(cache.clone()));
    assert_eq!(http.fetch(&url).unwrap(), "first body");
    let entry = std::fs::read_dir(&cache).unwrap().next().unwrap().unwrap();
    let mut previous = std::fs::File::open(entry.path()).unwrap();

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
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        read_head(&mut stream);
        stream
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let _ = stream.read(&mut [0]);
        let _ = stream.write_all(ok("{}").as_bytes());
    });

    let loader = Loader::new(None, Arc::new(client(None)));
    let deadline = Instant::now() + Duration::from_millis(100);
    let result = loader.load_with_deadline(&id, deadline);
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
