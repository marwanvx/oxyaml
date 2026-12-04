//! A small LSP client that drives the built `oxyaml` binary over stdio. Shared by the
//! integration tests; no async, every wait has a timeout so a hung server fails the test.

#![allow(
    dead_code,
    reason = "each test binary uses a different part of this module"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
pub mod http;

const DEFAULT_TIMEOUT_SECS: u64 = 60;

/// Safety timeout for test waits so a hung server fails instead of stalling CI; overridable with
/// `OXYAML_TEST_TIMEOUT_SECS`.
pub fn timeout() -> Duration {
    static TIMEOUT: OnceLock<Duration> = OnceLock::new();
    *TIMEOUT.get_or_init(|| {
        let secs = std::env::var("OXYAML_TEST_TIMEOUT_SECS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(DEFAULT_TIMEOUT_SECS);
        Duration::from_secs(secs)
    })
}

/// How long to wait to prove that the server sends nothing.
pub const QUIET: Duration = Duration::from_millis(300);

/// JSON-RPC `InternalError`: the answer to a request whose handler panicked.
pub const INTERNAL_ERROR: i64 = -32603;

/// How a server process ended.
#[derive(Debug)]
pub struct Exit {
    pub code: Option<i32>,
    pub stderr: String,
}

pub struct Client {
    child: Child,
    stdin: Option<ChildStdin>,
    messages: Receiver<Value>,
    stderr: Receiver<String>,
    next_id: i64,
}

impl Client {
    pub fn spawn(args: &[&str]) -> Self {
        Self::spawn_with_env(args, &[])
    }

    /// Spawns with extra environment variables; `OXYAML_LOG` is cleared unless given, so the
    /// developer's own setting never changes a test.
    pub fn spawn_with_env(args: &[&str], env: &[(&str, &str)]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_oxyaml"))
            .env_remove("OXYAML_LOG")
            .env("ALL_PROXY", "http://127.0.0.1:9")
            .env("NO_PROXY", "127.0.0.1")
            .env(
                "XDG_CACHE_HOME",
                std::env::temp_dir().join(format!("oxyaml-test-cache-{}", std::process::id())),
            )
            .envs(env.iter().copied())
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the oxyaml binary starts");
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("stdout is piped");
        let mut stderr = child.stderr.take().expect("stderr is piped");

        let (message_tx, messages) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            while let Some(message) = read_message(&mut reader) {
                if message_tx.send(message).is_err() {
                    break;
                }
            }
        });
        let (stderr_tx, stderr_rx) = mpsc::channel();
        thread::spawn(move || {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text);
            let _ = stderr_tx.send(text);
        });
        Self {
            child,
            stdin,
            messages,
            stderr: stderr_rx,
            next_id: 1,
        }
    }

    pub fn send(&mut self, message: &Value) {
        let body = message.to_string();
        let stdin = self.stdin.as_mut().expect("stdin is open");
        write!(stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).expect("write to server");
        stdin.flush().expect("flush to server");
    }

    pub fn notify(&mut self, method: &str, params: &Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    /// Sends a request and returns its whole response message (`result` or `error`).
    pub fn request(&mut self, method: &str, params: &Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let message = self.recv();
            if message.get("id") == Some(&json!(id)) && message.get("method").is_none() {
                return message;
            }
        }
    }

    /// Waits for the next message from the server.
    pub fn recv(&self) -> Value {
        self.messages
            .recv_timeout(timeout())
            .expect("the server sends a message in time")
    }

    /// Answers a request the server sent.
    pub fn respond(&mut self, request: &Value, result: &Value) {
        self.send(&json!({"jsonrpc": "2.0", "id": request["id"], "result": result}));
    }

    /// Answers a request the server sent with an error.
    pub fn respond_error(&mut self, request: &Value, message: &str) {
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": request["id"],
            "error": {"code": INTERNAL_ERROR, "message": message}
        }));
    }

    /// A client that has initialized a server with no capabilities.
    pub fn spawn_initialized() -> Self {
        let mut client = Self::spawn(&["--stdio"]);
        client.initialize(&json!({}));
        client
    }

    /// A client that has sent `initialize` with `capabilities` and then `initialized`.
    pub fn spawn_started(capabilities: &Value) -> Self {
        let mut client = Self::spawn(&["--stdio"]);
        client.initialize(capabilities);
        client.notify("initialized", &json!({}));
        client
    }

    /// The next message if one arrives within `wait`; used to prove that nothing else is sent.
    pub fn recv_within(&self, wait: Duration) -> Option<Value> {
        self.messages.recv_timeout(wait).ok()
    }

    /// `initialize` with the given client capabilities; returns the `result` object.
    pub fn initialize(&mut self, capabilities: &Value) -> Value {
        self.initialize_with(&json!({"rootUri": null}), capabilities)
    }

    /// `initialize` with extra params (`rootUri`, `workspaceFolders`) and the client capabilities.
    pub fn initialize_with(&mut self, params: &Value, capabilities: &Value) -> Value {
        let mut params = params.clone();
        params["processId"] = Value::Null;
        params["capabilities"] = capabilities.clone();
        self.request("initialize", &params)["result"].clone()
    }

    /// `initialize` and `initialized`, with capabilities of a typical editor.
    pub fn start(&mut self) -> Value {
        let result = self.initialize(&editor_capabilities());
        self.notify("initialized", &json!({}));
        result
    }

    /// `shutdown` request; returns the whole response.
    pub fn shutdown(&mut self) -> Value {
        self.request("shutdown", &Value::Null)
    }

    pub fn exit(&mut self) {
        self.notify("exit", &Value::Null);
    }

    /// Closes stdin and waits for the process to end.
    pub fn wait_exit(&mut self) -> Exit {
        drop(self.stdin.take());
        let deadline = Instant::now() + timeout();
        let code = loop {
            if let Some(status) = self.child.try_wait().expect("wait for the server") {
                break status.code();
            }
            if Instant::now() > deadline {
                let _ = self.child.kill();
                panic!("the server did not exit in time");
            }
            thread::sleep(Duration::from_millis(10));
        };
        let stderr = self.stderr.recv_timeout(timeout()).unwrap_or_default();
        Exit { code, stderr }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// Client capabilities of a typical editor: enough for the server to see every feature it could use.
pub fn editor_capabilities() -> Value {
    json!({
        "general": {"positionEncodings": ["utf-16"]},
        "textDocument": {
            "synchronization": {"dynamicRegistration": true},
            "completion": {"completionItem": {"snippetSupport": true}},
            "publishDiagnostics": {}
        },
        "workspace": {
            "workspaceFolders": true,
            "didChangeConfiguration": {"dynamicRegistration": true}
        }
    })
}

/// Capabilities of a client that answers `workspace/configuration`.
pub fn configuration_capabilities() -> Value {
    json!({"workspace": {"configuration": true}})
}

fn read_message(reader: &mut impl BufRead) -> Option<Value> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("Content-Length: ") {
            length = value.parse::<usize>().ok();
        }
    }
    let mut body = vec![0; length?];
    reader.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}
