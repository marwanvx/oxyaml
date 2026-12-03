//! Code-action capabilities and the `yamlCommands.test.ts` cases over stdio.

mod common;

use common::Client;
use serde_json::{Value, json};

const URI: &str = "file:///work/actions.yaml";

fn receive(client: &Client, method: &str) -> Value {
    loop {
        let message = client.recv();
        if message["method"] == method {
            return message;
        }
    }
}

#[test]
fn jump_to_schema_is_registered_and_opens_local_and_remote_schemas() {
    let mut client = Client::spawn(&["--stdio"]);
    let capabilities = client.initialize(&json!({"window": {"showDocument": {"support": true}}}));
    assert_eq!(capabilities["capabilities"]["codeActionProvider"], true);
    assert_eq!(
        capabilities["capabilities"]["executeCommandProvider"]["commands"],
        json!(["jumpToSchema"])
    );
    client.notify("initialized", &json!({}));

    let win_uri = if cfg!(windows) {
        "file:///a%3a/some/path/to/schema.json"
    } else {
        "file:///a%3A%5Csome%5Cpath%5Cto%5Cschema.json"
    };
    for (argument, folders, expected) in [
        (
            "file://some/path/schema.json",
            json!([]),
            "file://some/path/schema.json",
        ),
        (r"a:\some\path\to\schema.json", json!([]), win_uri),
        (
            "/some/path/to/schema.json",
            json!([]),
            "file:///some/path/to/schema.json",
        ),
        (
            "my-file.json",
            json!([{"uri":"vscode-test:///root/"}]),
            "vscode-test:/root/my-file.json",
        ),
        (
            "file:///root/schema.json",
            json!([{"uri":"vscode-remote://wsl+Test/root/"}]),
            "vscode-remote://wsl%2Btest/root/schema.json",
        ),
        (
            "https://example.com/a?raw=true",
            json!([]),
            "json-schema://example.com/a.json#https%3A%2F%2Fexample.com%2Fa%3Fraw%3Dtrue",
        ),
        (
            "https://Ä.Example/a%41%ZZ%42",
            json!([]),
            "json-schema://%C3%A4.example/a%2541%25ZZB.json#https%3A%2F%2F%C3%84.Example%2Fa%2541%25ZZ%2542",
        ),
    ] {
        client.send(&json!({
            "jsonrpc": "2.0", "id": "command", "method": "workspace/executeCommand",
            "params": {"command": "jumpToSchema", "arguments": [argument]},
        }));
        let workspace = receive(&client, "workspace/workspaceFolders");
        client.send(&json!({"jsonrpc": "2.0", "id": workspace["id"], "result": folders}));
        let show = receive(&client, "window/showDocument");
        let mut actual = show["params"].clone();
        if cfg!(windows) && expected.starts_with("file://") {
            actual["uri"] = json!(actual["uri"].as_str().unwrap().to_lowercase());
        }
        assert_eq!(
            actual,
            json!({"uri": expected, "external": false, "takeFocus": true}),
            "{argument}"
        );
        client.send(&json!({"jsonrpc": "2.0", "id": show["id"], "result": {"success": false}}));
        loop {
            let response = client.recv();
            assert_ne!(response["method"], "window/showMessageRequest");
            if response["id"] == "command" {
                assert_eq!(response.get("result"), Some(&Value::Null));
                break;
            }
        }
    }
}

#[test]
fn uses_request_diagnostics_and_gates_the_schema_jump_on_client_support() {
    for supported in [false, true] {
        let mut client =
            Client::spawn_started(&json!({"window": {"showDocument": {"support": supported}}}));
        let range =
            json!({"start": {"line": 0, "character": 7}, "end": {"line": 0, "character": 13}});
        let diagnostic = json!({
            "range": range,
            "message": "Incorrect type. Expected \"boolean\".",
            "data": {"schemaUri": ["file:///work/schema.json"]},
        });
        let params = json!({
            "textDocument": {"uri": URI},
            "range": range,
            "context": {"diagnostics": [diagnostic], "only": ["refactor"]},
        });
        assert_eq!(
            client.request("textDocument/codeAction", &params)["result"],
            Value::Null
        );
        client.notify("textDocument/didOpen", &json!({
            "textDocument": {"uri": URI, "languageId": "yaml", "version": 1, "text": "valid: 'TrUe'"},
        }));
        let response = client.request("textDocument/codeAction", &params);
        let actions = response["result"].as_array().unwrap();
        assert_eq!(
            actions[0],
            json!({
                "title": "Convert to boolean",
                "kind": "quickfix",
                "edit": {"changes": {(URI): [{"range": range, "newText": "true"}]}},
            })
        );
        assert_eq!(actions.len(), 1 + usize::from(supported));
        if supported {
            assert_eq!(
                actions[1]["command"],
                json!({
                    "title": "JumpToSchema", "command": "jumpToSchema",
                    "arguments": ["file:///work/schema.json"],
                })
            );
            assert_eq!(actions[1]["diagnostics"], json!([diagnostic]));
        }
    }
}

fn pull_configured(yaml: &Value) -> Client {
    let mut client = Client::spawn_started(&json!({"workspace": {"configuration": true}}));
    let request = receive(&client, "workspace/configuration");
    let mut yaml = yaml.clone();
    yaml["schemaStore"] = json!({"enable": false});
    yaml["kubernetesCRDStore"] = json!({"enable": false});
    client.respond(&request, &json!([yaml, {}, {}, {}]));
    client
}

fn published_diagnostics(client: &Client) -> Value {
    receive(client, "textDocument/publishDiagnostics")["params"]["diagnostics"].clone()
}

/// yls `test/code-action-schema.test.ts`.
#[test]
fn yls_code_action_schema() {
    let schema = json!({
        "type": "object",
        "properties": {"analytics": {"type": "boolean"}},
    });
    for (text, end_char, new_text) in [
        ("analytics: \"false\"", 18, "false"),
        ("analytics: 'true'", 17, "true"),
    ] {
        let mut client = pull_configured(&json!({}));
        client.notify("yaml/registerCustomSchemaRequest", &json!({}));
        client.notify(
            "textDocument/didOpen",
            &json!({"textDocument": {"uri": URI, "languageId": "yaml", "version": 1, "text": text}}),
        );
        let schema_req = receive(&client, "custom/schema/request");
        client.respond(&schema_req, &json!(["custom://schema.json"]));
        let content_req = receive(&client, "custom/schema/content");
        client.respond(&content_req, &json!(schema.to_string()));
        let diagnostics = published_diagnostics(&client);
        let range = json!({"start": {"line": 0, "character": 11}, "end": {"line": 0, "character": end_char}});
        let actions = client.request(
            "textDocument/codeAction",
            &json!({"textDocument": {"uri": URI}, "range": range, "context": {"diagnostics": diagnostics}}),
        )["result"]
            .clone();
        assert_eq!(
            actions,
            json!([{
                "title": "Convert to boolean",
                "kind": "quickfix",
                "edit": {"changes": {(URI): [{"range": range, "newText": new_text}]}},
            }])
        );
    }
}

#[test]
fn whitespace_flow_map_after_validation_reports_null_parent() {
    let mut client = pull_configured(&json!({"style": {"flowMapping": "forbid"}}));
    client.notify(
        "textDocument/didOpen",
        &json!({"textDocument": {"uri": URI, "languageId": "yaml", "version": 1, "text": "\n"}}),
    );
    let diagnostics = published_diagnostics(&client);
    assert_eq!(diagnostics.as_array().map(Vec::len), Some(1));
    assert_eq!(diagnostics[0]["code"], "flowMap");
    let response = client.request(
        "textDocument/codeAction",
        &json!({
            "textDocument": {"uri": URI},
            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 1, "character": 0}},
            "context": {"diagnostics": diagnostics},
        }),
    );
    assert_eq!(response["error"]["code"], common::INTERNAL_ERROR);
    assert_eq!(
        response["error"]["message"],
        "Request textDocument/codeAction failed with message: Cannot read properties of null (reading 'type')"
    );
}
