//! Server-lifecycle scenarios of openspec/changes/m0-foundation/specs/server-lifecycle,
//! against the built binary.

mod common;

use std::process::Command;
use std::time::{Duration, Instant};

use common::{Client, INTERNAL_ERROR, editor_capabilities};
use serde_json::{Value, json};

const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const SERVER_NOT_INITIALIZED: i64 = -32002;
const REQUEST_CANCELLED: i64 = -32800;

#[test]
fn launch_flags() {
    // Default and --stdio serve LSP; an unknown flag is ignored (DIFFERENCES.md entry 5).
    for args in [&[][..], &["--stdio"], &["--some-flag"]] {
        let mut client = Client::spawn(args);
        let result = client.start();
        assert_eq!(result["serverInfo"]["name"], "oxyaml", "args {args:?}");
    }

    // The other transports exit with code 2 and say so on stderr.
    for args in [
        &["--node-ipc"][..],
        &["--socket=1"],
        &["--socket", "1"],
        &["--pipe=x"],
        &["--pipe", "x"],
    ] {
        let exit = Client::spawn(args).wait_exit();
        assert_eq!(exit.code, Some(2), "args {args:?}");
        assert!(
            exit.stderr.contains(args[0].split('=').next().unwrap()),
            "{}",
            exit.stderr
        );
        assert!(
            exit.stderr.contains("only stdio is supported"),
            "{}",
            exit.stderr
        );
    }
}

#[test]
fn version_flag_prints_the_bare_version_like_yls() {
    let output = Command::new(env!("CARGO_BIN_EXE_oxyaml"))
        .arg("--version")
        .output()
        .expect("the binary runs");
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        env!("CARGO_PKG_VERSION")
    );
}

#[test]
fn server_info() {
    let mut client = Client::spawn(&["--stdio"]);
    let result = client.start();
    assert_eq!(
        result["serverInfo"],
        json!({"name": "oxyaml", "version": env!("CARGO_PKG_VERSION")})
    );
}

#[test]
fn capabilities_per_milestone() {
    // Advertise each LSP feature once its route is implemented.
    let mut client = Client::spawn(&["--stdio"]);
    let capabilities = client.start()["capabilities"].clone();
    let advertised: Vec<&String> = capabilities
        .as_object()
        .expect("an object")
        .keys()
        .collect();
    assert_eq!(
        advertised,
        [
            "textDocumentSync",
            "completionProvider",
            "hoverProvider",
            "definitionProvider",
            "documentSymbolProvider",
            "codeActionProvider",
            "codeLensProvider",
            "documentLinkProvider",
            "documentFormattingProvider",
            "documentOnTypeFormattingProvider",
            "renameProvider",
            "foldingRangeProvider",
            "selectionRangeProvider",
            "executeCommandProvider",
            "workspace"
        ]
    );
    // Same value as yls: the bare kind `Incremental`.
    assert_eq!(capabilities["textDocumentSync"], json!(2));
}

#[test]
fn initialize_result_snapshot() {
    let mut client = Client::spawn(&["--stdio"]);
    let mut result = client.initialize(&editor_capabilities());
    // The version changes with every release; server_info pins it.
    result["serverInfo"]["version"] = Value::from("[version]");
    insta::assert_json_snapshot!(result);
}

#[test]
fn utf8_is_selected_when_the_client_offers_it() {
    let mut client = Client::spawn(&["--stdio"]);
    let result = client.initialize(&json!({"general": {"positionEncodings": ["utf-8", "utf-16"]}}));
    assert_eq!(result["capabilities"]["positionEncoding"], "utf-8");
}

#[test]
fn utf16_is_not_advertised_so_the_result_equals_yls() {
    let mut client = Client::spawn(&["--stdio"]);
    let result = client.initialize(&json!({"general": {"positionEncodings": ["utf-16"]}}));
    assert_eq!(result["capabilities"].get("positionEncoding"), None);
}

#[test]
fn shutdown_returns_null_then_exit_code_0() {
    let mut client = Client::spawn(&["--stdio"]);
    client.start();
    let response = client.shutdown();
    assert_eq!(response["result"], Value::Null);
    assert!(response.get("error").is_none());
    client.exit();
    assert_eq!(client.wait_exit().code, Some(0));
}

#[test]
fn exit_without_shutdown_code_1() {
    let mut client = Client::spawn(&["--stdio"]);
    client.start();
    client.exit();
    assert_eq!(client.wait_exit().code, Some(1));
}

#[test]
fn exit_before_initialize_code_1() {
    let mut client = Client::spawn(&["--stdio"]);
    client.exit();
    assert_eq!(client.wait_exit().code, Some(1));
}

#[test]
fn request_after_shutdown_invalid_request() {
    let mut client = Client::spawn(&["--stdio"]);
    client.start();
    client.shutdown();
    let response = client.request("textDocument/hover", &json!({}));
    assert_eq!(response["error"]["code"], INVALID_REQUEST);
    client.exit();
    assert_eq!(client.wait_exit().code, Some(0));
}

#[test]
fn request_before_initialize_server_not_initialized() {
    let mut client = Client::spawn(&["--stdio"]);
    let response = client.request("textDocument/hover", &json!({}));
    assert_eq!(response["error"]["code"], SERVER_NOT_INITIALIZED);
    // The session is still usable afterwards.
    assert_eq!(client.start()["serverInfo"]["name"], "oxyaml");
}

#[test]
fn unhandled_request_method_not_found() {
    let mut client = Client::spawn(&["--stdio"]);
    client.start();
    let response = client.request("textDocument/typeDefinition", &json!({}));
    assert_eq!(response["error"]["code"], METHOD_NOT_FOUND);
}

#[test]
fn closed_stdin_without_exit_code_1() {
    let mut client = Client::spawn(&["--stdio"]);
    client.start();
    assert_eq!(client.wait_exit().code, Some(1));
}

// Scheduler scenarios. `oxyaml/test/*` exist only in builds with the `test-requests` feature, which
// this crate's dev-dependency on oxyaml_server turns on.

#[test]
fn cancelled_request_gets_request_cancelled() {
    let mut client = Client::spawn(&["--stdio"]);
    client.start();
    client.send(&json!({"jsonrpc": "2.0", "id": 100, "method": "oxyaml/test/block", "params": {}}));
    client.notify("$/cancelRequest", &json!({"id": 100}));

    let response = client.recv();
    assert_eq!(response["id"], 100);
    assert_eq!(response["error"]["code"], REQUEST_CANCELLED);

    // The handler sees its token cancelled and finishes; its answer must be dropped, so nothing
    // else may arrive for id 100.
    assert_eq!(client.recv_within(Duration::from_millis(300)), None);
    let echo = client.request("oxyaml/test/echo", &json!("still serving"));
    assert_eq!(echo["result"], "still serving");
}

#[test]
fn cancelling_a_finished_request_is_ignored() {
    let mut client = Client::spawn(&["--stdio"]);
    client.start();
    let echo = client.request("oxyaml/test/echo", &json!(1));
    assert_eq!(echo["result"], 1);
    client.notify("$/cancelRequest", &json!({"id": 1}));
    assert_eq!(client.recv_within(Duration::from_millis(200)), None);
}

#[test]
fn handler_panic_gets_internal_error_and_server_keeps_serving() {
    let mut client = Client::spawn(&["--stdio"]);
    client.start();
    let response = client.request("oxyaml/test/panic", &json!({}));
    assert_eq!(response["error"]["code"], INTERNAL_ERROR);
    let echo = client.request("oxyaml/test/echo", &json!("next"));
    assert_eq!(echo["result"], "next");
}

#[test]
fn background_handler_panic_gets_internal_error_and_server_keeps_serving() {
    let mut client = Client::spawn(&["--stdio"]);
    client.start();
    // Twice as often as there can be workers, so a worker lost to a panic would starve the pool.
    for _ in 0..20 {
        let response = client.request("oxyaml/test/panicInBackground", &json!({}));
        assert_eq!(response["error"]["code"], INTERNAL_ERROR);
    }
    let block = client.request("oxyaml/test/block", &json!({"timeoutMs": 10}));
    assert_eq!(block["result"], "timeout");
}

#[test]
fn notification_panic_keeps_serving() {
    let mut client = Client::spawn(&["--stdio"]);
    client.start();
    client.notify("oxyaml/test/panicNotification", &json!({}));
    let echo = client.request("oxyaml/test/echo", &json!("next"));
    assert_eq!(echo["result"], "next");
}

#[test]
fn background_task_does_not_block_other_requests() {
    let mut client = Client::spawn(&["--stdio"]);
    client.start();
    client.send(&json!({"jsonrpc": "2.0", "id": 100, "method": "oxyaml/test/block", "params": {}}));
    let echo = client.request("oxyaml/test/echo", &json!("while blocked"));
    assert_eq!(echo["result"], "while blocked");
}

#[test]
fn shutdown_while_a_background_task_runs_exits_cleanly() {
    let mut client = Client::spawn(&["--stdio"]);
    client.start();
    client.send(&json!({"jsonrpc": "2.0", "id": 100, "method": "oxyaml/test/block", "params": {}}));
    let response = client.shutdown();
    assert_eq!(response["result"], Value::Null);
    client.exit();
    let started = Instant::now();
    assert_eq!(client.wait_exit().code, Some(0));
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "exit waited for the blocked task"
    );
}

#[test]
fn request_unknown_to_the_scheduler_is_method_not_found() {
    let mut client = Client::spawn(&["--stdio"]);
    client.start();
    let response = client.request("oxyaml/test/nope", &json!({}));
    assert_eq!(response["error"]["code"], METHOD_NOT_FOUND);
}
