//! End-to-end `textDocument/codeLens`, `codeLens/resolve`, `workspace/executeCommand`
//! (`jumpToSchema`), configuration-pull waiting, and `workspace/codeLens/refresh` tests
//! against the built `oxyaml` binary.

mod common;

use std::path::Path;

use common::http::{HttpServer, reply};
use common::{Client, QUIET, configuration_capabilities};
use serde_json::{Value, json};
use url::Url;

const DOC_URI: &str = "file:///work/ci/deploy.yaml";

fn open(client: &mut Client, uri: &str, text: &str) {
    client.notify(
        "textDocument/didOpen",
        &json!({"textDocument": {"uri": uri, "languageId": "yaml", "version": 1, "text": text}}),
    );
}

fn vscode_file_uri(path: &Path) -> String {
    let uri = Url::from_file_path(path).expect("absolute local path");
    if cfg!(windows) {
        let rest = uri
            .as_str()
            .strip_prefix("file:///")
            .expect("Windows file URI");
        format!(
            "file:///{}%3A{}",
            rest[..1].to_ascii_lowercase(),
            &rest[2..]
        )
    } else {
        uri.to_string()
    }
}

fn next_request(client: &Client, method: &str) -> Value {
    loop {
        let message = client.recv();
        if message["method"] == method && message.get("id").is_some() {
            return message;
        }
    }
}

fn temp_schema_file(name: &str, content: &str) -> (std::path::PathBuf, String) {
    let dir = std::env::temp_dir().join(format!("oxyaml-codelens-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("s.json");
    std::fs::write(&path, content).expect("schema file");
    let uri = vscode_file_uri(&path);
    (dir, uri)
}

#[test]
fn capabilities_advertise_code_lens_and_execute_command() {
    let mut client = Client::spawn(&["--stdio"]);
    let caps = client.initialize(&json!({}))["capabilities"].clone();
    assert_eq!(caps["codeLensProvider"], json!({"resolveProvider": false}));
    assert_eq!(
        caps["executeCommandProvider"],
        json!({"commands": ["jumpToSchema"]})
    );
}

#[test]
fn closed_document_answers_null() {
    let mut client = Client::spawn_started(&json!({}));
    let response = client.request(
        "textDocument/codeLens",
        &json!({"textDocument": {"uri": DOC_URI}}),
    );
    assert_eq!(response["result"], Value::Null);
}

#[test]
fn waits_for_configuration_update_before_providing_code_lens() {
    let (dir, schema_uri) = temp_schema_file("wait-pull", r#"{"title": "WaitPull"}"#);
    let mut client = Client::spawn_started(&configuration_capabilities());
    let config_req = next_request(&client, "workspace/configuration");

    open(&mut client, DOC_URI, "foo: bar\n");
    client.send(&json!({
        "jsonrpc": "2.0",
        "id": 42,
        "method": "textDocument/codeLens",
        "params": {"textDocument": {"uri": DOC_URI}}
    }));

    // Must not answer before the workspace/configuration pull completes.
    assert_eq!(client.recv_within(QUIET), None);

    client.respond(
        &config_req,
        &json!([
            {"schemaStore": {"enable": false}, "schemas": {schema_uri.clone(): ["ci/*.yaml"]}},
            {},
            {},
            {}
        ]),
    );

    let response = loop {
        let msg = client.recv();
        if msg.get("id") == Some(&json!(42)) {
            break msg;
        }
    };
    assert_eq!(
        response["result"],
        json!([{
            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}},
            "command": {
                "title": "WaitPull (s.json)",
                "command": "jumpToSchema",
                "arguments": [schema_uri]
            }
        }])
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn unanswered_configuration_does_not_hold_code_lens() {
    let mut client = Client::spawn_started(&configuration_capabilities());
    next_request(&client, "workspace/configuration");
    open(&mut client, DOC_URI, "foo: bar\n");
    client.send(&json!({
        "jsonrpc": "2.0",
        "id": 42,
        "method": "textDocument/codeLens",
        "params": {"textDocument": {"uri": DOC_URI}}
    }));
    assert_eq!(client.recv_within(QUIET), None);
    let response = client
        .recv_within(std::time::Duration::from_secs(5))
        .expect("codeLens answers even without a configuration response");
    assert_eq!(response["id"], 42);
    assert_eq!(response["result"], json!([]));
}

#[test]
fn schemastore_catalog_provides_name_and_description_in_code_lens_title() {
    let http = HttpServer::bind();
    let mut client = Client::spawn_started(&configuration_capabilities());
    let config_req = next_request(&client, "workspace/configuration");
    let schema_url = http.url("/ci-schema.json");
    let catalog_url = http.url("/catalog.json");
    client.respond(
        &config_req,
        &json!([
            {"schemaStore": {"enable": true, "url": catalog_url}},
            {},
            {},
            {}
        ]),
    );

    let catalog_req = http.request("/catalog.json");
    let catalog_body = json!({
        "schemas": [{
            "name": "CI Workflow",
            "description": "CI configuration schema",
            "url": schema_url,
            "fileMatch": ["ci/*.yaml"]
        }]
    })
    .to_string();
    reply(catalog_req, &catalog_body);
    let schema_server = std::thread::spawn(move || {
        let req = http.request("/ci-schema.json");
        reply(req, r#"{"type": "object"}"#);
    });

    // Wait briefly until catalog load finishes, then query codeLens.
    open(&mut client, DOC_URI, "foo: bar\n");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut lenses = Value::Null;
    while std::time::Instant::now() < deadline {
        let res = client.request(
            "textDocument/codeLens",
            &json!({"textDocument": {"uri": DOC_URI}}),
        );
        if res["result"].as_array().is_some_and(|a| !a.is_empty()) {
            lenses = res["result"].clone();
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let _ = schema_server.join();
    assert_eq!(
        lenses,
        json!([{
            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}},
            "command": {
                "title": "CI Workflow - CI configuration schema (ci-schema.json)",
                "command": "jumpToSchema",
                "arguments": [schema_url]
            }
        }])
    );
}

#[test]
fn code_lens_resolve_is_identity() {
    let mut client = Client::spawn_started(&json!({}));
    let lens = json!({
        "range": {"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 0}},
        "command": {
            "title": "schema.json",
            "command": "jumpToSchema",
            "arguments": ["https://example.com/schema.json"]
        },
        "data": {"custom": 123}
    });
    let response = client.request("codeLens/resolve", &lens);
    assert_eq!(response["result"], lens);
}

#[test]
fn execute_command_jump_to_schema_rewrites_uri_and_calls_show_document() {
    let mut client = Client::spawn_started(&json!({}));
    client.send(&json!({
        "jsonrpc": "2.0",
        "id": 99,
        "method": "workspace/executeCommand",
        "params": {
            "command": "jumpToSchema",
            "arguments": ["https://example.com/draft/schema"]
        }
    }));

    let ws_req = next_request(&client, "workspace/workspaceFolders");
    assert_eq!(ws_req["params"], Value::Null);
    client.respond(&ws_req, &json!([]));

    let show_req = next_request(&client, "window/showDocument");
    assert_eq!(
        show_req["params"],
        json!({
            "uri": "json-schema://example.com/draft/schema.json#https%3A%2F%2Fexample.com%2Fdraft%2Fschema",
            "external": false,
            "takeFocus": true
        })
    );
    client.respond(&show_req, &json!({"success": true}));

    let response = loop {
        let msg = client.recv();
        if msg.get("id") == Some(&json!(99)) {
            break msg;
        }
    };
    assert_eq!(response["result"], Value::Null);
}

#[test]
fn execute_command_shows_error_message_when_show_document_returns_false() {
    let mut client = Client::spawn_started(&json!({}));
    client.send(&json!({
        "jsonrpc": "2.0",
        "id": 101,
        "method": "workspace/executeCommand",
        "params": {
            "command": "jumpToSchema",
            "arguments": ["file:///tmp/missing.json"]
        }
    }));

    let ws_req = next_request(&client, "workspace/workspaceFolders");
    client.respond(&ws_req, &json!([]));

    let show_req = next_request(&client, "window/showDocument");
    assert_eq!(show_req["params"]["uri"], "file:///tmp/missing.json");
    client.respond(&show_req, &json!(false));

    let msg_req = next_request(&client, "window/showMessageRequest");
    assert_eq!(
        msg_req["params"],
        json!({
            "type": 1,
            "message": "Cannot open file:///tmp/missing.json",
            "actions": []
        })
    );
    client.respond(&msg_req, &Value::Null);

    let response = loop {
        let msg = client.recv();
        if msg.get("id") == Some(&json!(101)) {
            break msg;
        }
    };
    assert_eq!(response["result"], Value::Null);
}

#[test]
fn execute_command_unknown_command_returns_error() {
    let mut client = Client::spawn_started(&json!({}));
    let response = client.request(
        "workspace/executeCommand",
        &json!({"command": "unknownCmd", "arguments": []}),
    );
    assert_eq!(response["error"]["code"], common::INTERNAL_ERROR);
    assert!(
        response["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("unknownCmd"))
    );
}

#[test]
fn code_lens_refresh_sent_only_when_schemas_change_and_supported() {
    let mut client = Client::spawn_started(&json!({
        "workspace": {
            "configuration": true,
            "codeLens": {"refreshSupport": true}
        }
    }));
    // Initial pull: must NOT trigger workspace/codeLens/refresh.
    let first = next_request(&client, "workspace/configuration");
    client.respond(
        &first,
        &json!([
            {"schemaStore": {"enable": false}, "schemas": {"https://example.com/a.json": ["*.yaml"]}},
            {},
            {},
            {}
        ]),
    );
    assert_eq!(client.recv_within(QUIET), None);

    // Non-schema change: must NOT trigger workspace/codeLens/refresh.
    client.notify("workspace/didChangeConfiguration", &json!({}));
    let second = next_request(&client, "workspace/configuration");
    client.respond(
        &second,
        &json!([
            {"validate": false, "schemaStore": {"enable": false}, "schemas": {"https://example.com/a.json": ["*.yaml"]}},
            {},
            {},
            {}
        ]),
    );
    assert_eq!(client.recv_within(QUIET), None);

    // Schema change: MUST trigger workspace/codeLens/refresh.
    client.notify("workspace/didChangeConfiguration", &json!({}));
    let third = next_request(&client, "workspace/configuration");
    client.respond(
        &third,
        &json!([
            {"validate": false, "schemaStore": {"enable": false}, "schemas": {"https://example.com/b.json": ["*.yaml"]}},
            {},
            {},
            {}
        ]),
    );
    let refresh = next_request(&client, "workspace/codeLens/refresh");
    assert_eq!(refresh["method"], "workspace/codeLens/refresh");
    client.respond(&refresh, &Value::Null);
}

#[test]
fn code_lens_refresh_not_sent_without_refresh_support() {
    let mut client = Client::spawn_started(&configuration_capabilities());
    let first = next_request(&client, "workspace/configuration");
    client.respond(
        &first,
        &json!([
            {"schemaStore": {"enable": false}, "schemas": {"https://example.com/a.json": ["*.yaml"]}},
            {},
            {},
            {}
        ]),
    );
    client.notify("workspace/didChangeConfiguration", &json!({}));
    let second = next_request(&client, "workspace/configuration");
    client.respond(
        &second,
        &json!([
            {"schemaStore": {"enable": false}, "schemas": {"https://example.com/b.json": ["*.yaml"]}},
            {},
            {},
            {}
        ]),
    );
    assert_eq!(client.recv_within(QUIET), None);
}

#[test]
fn execute_command_resolves_relative_and_non_file_workspace_uris() {
    let mut client = Client::spawn_started(&json!({}));

    // Relative URI with 1 workspace folder.
    client.send(&json!({
        "jsonrpc": "2.0",
        "id": 201,
        "method": "workspace/executeCommand",
        "params": {"command": "jumpToSchema", "arguments": ["schemas/a.json"]}
    }));
    let ws = next_request(&client, "workspace/workspaceFolders");
    client.respond(&ws, &json!([{"name": "w", "uri": "file:///work/"}]));
    let show = next_request(&client, "window/showDocument");
    assert_eq!(show["params"]["uri"], "file:///work/schemas/a.json");
    client.respond(&show, &json!({"success": true}));
    let res = loop {
        let msg = client.recv();
        if msg.get("id") == Some(&json!(201)) {
            break msg;
        }
    };
    assert_eq!(res["result"], Value::Null);

    // file:// URI with 1 non-file workspace folder.
    client.send(&json!({
        "jsonrpc": "2.0",
        "id": 202,
        "method": "workspace/executeCommand",
        "params": {"command": "jumpToSchema", "arguments": ["file:///work/schemas/a.json"]}
    }));
    let ws = next_request(&client, "workspace/workspaceFolders");
    client.respond(
        &ws,
        &json!([{"name": "vfs", "uri": "vscode-vfs://github/owner/repo"}]),
    );
    let show = next_request(&client, "window/showDocument");
    assert_eq!(
        show["params"]["uri"],
        "vscode-vfs://github/work/schemas/a.json"
    );
    client.respond(&show, &json!({"success": true}));
    let res = loop {
        let msg = client.recv();
        if msg.get("id") == Some(&json!(202)) {
            break msg;
        }
    };
    assert_eq!(res["result"], Value::Null);
}

#[test]
fn cancelled_code_lens_while_waiting_for_configuration_returns_request_cancelled() {
    let mut client = Client::spawn_started(&configuration_capabilities());
    let config_req = next_request(&client, "workspace/configuration");
    open(&mut client, DOC_URI, "foo: bar\n");
    client.send(&json!({
        "jsonrpc": "2.0",
        "id": 301,
        "method": "textDocument/codeLens",
        "params": {"textDocument": {"uri": DOC_URI}}
    }));
    client.notify("$/cancelRequest", &json!({"id": 301}));

    let cancel_res = loop {
        let msg = client.recv();
        if msg.get("id") == Some(&json!(301)) {
            break msg;
        }
    };
    assert_eq!(cancel_res["error"]["code"], -32800);

    // Completing the configuration pull afterwards revalidates the open document,
    // and must not emit a duplicate response for id 301.
    client.respond(
        &config_req,
        &json!([{"schemaStore": {"enable": false}}, {}, {}, {}]),
    );
    while let Some(msg) = client.recv_within(QUIET) {
        assert_ne!(
            msg.get("id"),
            Some(&json!(301)),
            "unexpected response: {msg}"
        );
    }
}
