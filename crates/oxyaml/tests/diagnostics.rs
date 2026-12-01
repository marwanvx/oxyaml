//! Push diagnostics (spec: yaml-syntax-diagnostics), against the built binary. Expected values are what the oracle
//! published for the same text (tools/parity/recorded/diagnostics).

mod common;

use common::{Client, QUIET};
use serde_json::{Value, json};

const URI: &str = "file:///work/a.yaml";
/// tools/corpus/broken/07-duplicate-key.yaml
const DUPLICATE_KEY: &str = include_str!("../../../tools/corpus/broken/07-duplicate-key.yaml");

fn open(client: &mut Client, text: &str, version: i32) {
    client.notify(
        "textDocument/didOpen",
        &json!({"textDocument": {"uri": URI, "languageId": "yaml", "version": version, "text": text}}),
    );
}

/// The next `publishDiagnostics` for the document.
fn published(client: &Client) -> Value {
    loop {
        let message = client.recv();
        if message["method"] == "textDocument/publishDiagnostics" {
            return message["params"].clone();
        }
    }
}

#[test]
fn a_broken_file_gets_the_oracles_diagnostic() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, DUPLICATE_KEY, 1);
    assert_eq!(
        published(&client),
        json!({
            "uri": URI,
            "diagnostics": [{
                "code": 0,
                "message": "Map keys must be unique",
                "range": {"start": {"line": 9, "character": 2}, "end": {"line": 9, "character": 9}},
                "severity": 1,
                "source": "YAML"
            }]
        })
    );
}

#[test]
fn an_unused_anchor_is_a_tagged_hint_and_a_change_republishes() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "a: &x 1\n", 1);
    let params = published(&client);
    assert_eq!(
        params["diagnostics"],
        json!([{
            "code": 0,
            "message": "Unused anchor \"&x\"",
            "range": {"start": {"line": 0, "character": 3}, "end": {"line": 0, "character": 5}},
            "severity": 3,
            "source": "YAML",
            "tags": [1]
        }])
    );
    client.notify(
        "textDocument/didChange",
        &json!({"textDocument": {"uri": URI, "version": 2}, "contentChanges": [{"text": "a: 1\n"}]}),
    );
    assert_eq!(published(&client)["diagnostics"], json!([]));
}

#[test]
fn closing_clears_the_diagnostics() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "a: [\n", 1);
    assert_ne!(published(&client)["diagnostics"], json!([]));
    client.notify(
        "textDocument/didClose",
        &json!({"textDocument": {"uri": URI}}),
    );
    assert_eq!(published(&client), json!({"uri": URI, "diagnostics": []}));
    assert!(client.recv_within(QUIET).is_none());
}
