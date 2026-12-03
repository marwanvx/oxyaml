//! On-type formatting against the built binary.

mod common;

use common::{Client, INTERNAL_ERROR};
use serde_json::{Value, json};

const URI: &str = "file:///work/on-type.yaml";

fn request(client: &mut Client, ch: &str, tab_size: u32) -> Value {
    client.request(
        "textDocument/onTypeFormatting",
        &json!({
            "textDocument": {"uri": URI},
            "position": {"line": 1, "character": 0},
            "ch": ch,
            "options": {"tabSize": tab_size, "insertSpaces": false}
        }),
    )
}

fn open(client: &mut Client) {
    client.notify(
        "textDocument/didOpen",
        &json!({"textDocument": {"uri": URI, "languageId": "yaml", "version": 1, "text": "key:\n"}}),
    );
}

#[test]
fn formats_on_newline_even_when_document_formatting_is_disabled() {
    let mut client = Client::spawn_started(&json!({}));
    client.notify(
        "workspace/didChangeConfiguration",
        &json!({"settings": {"yaml": {"format": {"enable": false}}}}),
    );
    open(&mut client);
    let response = request(&mut client, "\n", 3);
    assert_eq!(
        response.get("result"),
        Some(&json!([{
            "range": {
                "start": {"line": 1, "character": 0},
                "end": {"line": 1, "character": 0}
            },
            "newText": "   "
        }])),
        "{response}"
    );
    assert_eq!(
        request(&mut client, "\t", 3).get("result"),
        Some(&Value::Null)
    );
}

#[test]
fn an_unopened_document_returns_null() {
    let mut client = Client::spawn_started(&json!({}));
    assert_eq!(
        request(&mut client, "\n", 2).get("result"),
        Some(&Value::Null)
    );
}

#[test]
fn a_tab_size_above_the_oracles_string_limit_returns_an_error() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client);
    assert_eq!(
        request(&mut client, "\n", u32::MAX)["error"],
        json!({
            "code": INTERNAL_ERROR,
            "message": "Request textDocument/onTypeFormatting failed with message: Invalid string length"
        })
    );
}
