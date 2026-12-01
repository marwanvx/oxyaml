//! Logging scenarios (server-lifecycle spec, "Logging"), against the built binary.

mod common;

use std::time::Duration;

use common::Client;
use serde_json::{Value, json};

const QUIET: Duration = Duration::from_millis(300);
const INTERNAL_ERROR: i64 = -32603;
const ERROR: i64 = 1;
const INFO: i64 = 3;

fn log_with(level: &str) -> Client {
    Client::spawn_with_env(&["--stdio"], &[("OXYAML_LOG", level)])
}

/// Runs a session of one echo request and returns what the server wrote to stderr.
fn stderr_of_a_session(mut client: Client) -> String {
    client.start();
    client.request("oxyaml/test/echo", &json!("x"));
    client.shutdown();
    client.exit();
    client.wait_exit().stderr
}

fn is_log_message(message: &Value, kind: i64) -> bool {
    message["method"] == "window/logMessage" && message["params"]["type"] == kind
}

#[test]
fn debug_level_writes_debug_lines_to_stderr() {
    let stderr = stderr_of_a_session(log_with("debug"));
    assert!(stderr.contains("DEBUG"), "{stderr}");
    assert!(stderr.contains("request handled"), "{stderr}");
    assert!(stderr.contains("oxyaml/test/echo"), "{stderr}");
    assert!(stderr.contains("elapsed="), "{stderr}");
}

#[test]
fn default_level_is_quiet() {
    let stderr = stderr_of_a_session(Client::spawn(&["--stdio"]));
    assert_eq!(stderr, "");
}

#[test]
fn an_oxyaml_log_filter_can_target_one_module() {
    let stderr = stderr_of_a_session(log_with("oxyaml_server::lifecycle=debug,warn"));
    assert!(stderr.contains("server stopped"), "{stderr}");
    assert!(!stderr.contains("request handled"), "{stderr}");
}

#[test]
fn invalid_oxyaml_log_falls_back_to_the_default_and_warns_once() {
    let stderr = stderr_of_a_session(log_with("oxyaml=banana"));
    assert_eq!(stderr.matches("OXYAML_LOG").count(), 1, "{stderr}");
    assert!(stderr.contains("WARN"), "{stderr}");
    assert!(!stderr.contains("DEBUG"), "{stderr}");
}

#[test]
fn a_panic_is_logged_to_the_client_as_an_error() {
    let mut client = Client::spawn(&["--stdio"]);
    client.start();
    client.send(&json!({"jsonrpc": "2.0", "id": 7, "method": "oxyaml/test/panic", "params": {}}));
    let first = client.recv();
    let second = client.recv();
    let (log, response) = if first["method"] == "window/logMessage" {
        (first, second)
    } else {
        (second, first)
    };
    assert!(is_log_message(&log, ERROR), "{log}");
    assert!(
        log["params"]["message"]
            .as_str()
            .unwrap()
            .contains("handler panicked"),
        "{log}"
    );
    assert!(
        log["params"]["message"]
            .as_str()
            .unwrap()
            .contains("oxyaml/test/panic"),
        "{log}"
    );
    assert_eq!(response["error"]["code"], INTERNAL_ERROR);
}

#[test]
fn nothing_is_sent_to_the_client_before_initialize_is_answered() {
    let mut client = log_with("debug");
    client.send(&json!({"jsonrpc": "2.0", "id": 1, "method": "textDocument/hover", "params": {}}));
    let first = client.recv();
    assert_eq!(first["id"], 1, "the answer comes first: {first}");
    client.send(&json!({"jsonrpc": "2.0", "id": 2, "method": "initialize",
        "params": {"processId": null, "rootUri": null, "capabilities": {}}}));
    let answer = client.recv();
    assert_eq!(
        answer["id"], 2,
        "the initialize answer comes before any log message: {answer}"
    );
}

#[test]
fn the_client_gets_info_and_above_but_not_debug() {
    let mut client = log_with("debug");
    client.initialize(&json!({}));
    let info = client.recv();
    assert!(is_log_message(&info, INFO), "{info}");
    assert!(
        info["params"]["message"]
            .as_str()
            .unwrap()
            .contains("initialized"),
        "{info}"
    );

    client.send(&json!({"jsonrpc": "2.0", "id": 5, "method": "oxyaml/test/echo", "params": 1}));
    let response = client.recv();
    assert_eq!(
        response["id"], 5,
        "debug lines are not sent to the client: {response}"
    );
    assert_eq!(client.recv_within(QUIET), None);
}

#[test]
fn the_default_level_sends_no_info_to_the_client() {
    let mut client = Client::spawn(&["--stdio"]);
    client.initialize(&json!({}));
    assert_eq!(client.recv_within(QUIET), None);
}
