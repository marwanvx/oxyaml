//! Anchor definition, rename, and document links against the built binary (specs: anchors, document-links).

mod common;

use common::Client;
use serde_json::{Value, json};

const URI: &str = "file:///work/anchors.yaml";

fn open(client: &mut Client, text: &str) {
    client.notify(
        "textDocument/didOpen",
        &json!({"textDocument": {"uri": URI, "languageId": "yaml", "version": 1, "text": text}}),
    );
}

#[test]
fn the_navigation_providers_are_advertised_like_the_oracle() {
    let mut client = Client::spawn(&["--stdio"]);
    let capabilities = client.initialize(&json!({}))["capabilities"].clone();
    assert_eq!(capabilities["definitionProvider"], json!(true));
    assert_eq!(
        capabilities["renameProvider"],
        json!({"prepareProvider": true})
    );
    assert_eq!(capabilities["documentLinkProvider"], json!({}));
}

#[test]
fn definition_prepare_rename_and_rename_over_stdio() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "foo: &bar some\naaa: *bar\n");

    let def = client.request(
        "textDocument/definition",
        &json!({"textDocument": {"uri": URI}, "position": {"line": 1, "character": 7}}),
    );
    assert_eq!(
        def["result"],
        json!([{
            "targetUri": URI,
            "targetRange": {"start": {"line": 0, "character": 10}, "end": {"line": 1, "character": 0}},
            "targetSelectionRange": {"start": {"line": 0, "character": 10}, "end": {"line": 0, "character": 14}},
        }])
    );

    let prep = client.request(
        "textDocument/prepareRename",
        &json!({"textDocument": {"uri": URI}, "position": {"line": 1, "character": 7}}),
    );
    assert_eq!(
        prep["result"],
        json!({"start": {"line": 1, "character": 6}, "end": {"line": 1, "character": 9}})
    );

    let ren = client.request(
        "textDocument/rename",
        &json!({
            "textDocument": {"uri": URI},
            "position": {"line": 0, "character": 6},
            "newName": "baz",
        }),
    );
    assert_eq!(
        ren["result"],
        json!({
            "changes": {
                (URI): [
                    {"range": {"start": {"line": 0, "character": 6}, "end": {"line": 0, "character": 9}}, "newText": "baz"},
                    {"range": {"start": {"line": 1, "character": 6}, "end": {"line": 1, "character": 9}}, "newText": "baz"},
                ]
            }
        })
    );

    let bad = client.request(
        "textDocument/rename",
        &json!({
            "textDocument": {"uri": URI},
            "position": {"line": 0, "character": 6},
            "newName": "bad[0]",
        }),
    );
    assert_eq!(bad["error"]["code"], json!(-32602));
    assert_eq!(
        bad["error"]["message"],
        json!("Anchor name cannot contain '['")
    );
}

#[test]
fn document_links_and_unopened_document_responses() {
    let mut client = Client::spawn_started(&json!({}));

    let missing_uri = "file:///work/missing.yaml";
    assert_eq!(
        client.request(
            "textDocument/definition",
            &json!({"textDocument": {"uri": missing_uri}, "position": {"line": 0, "character": 0}}),
        )["result"],
        Value::Null
    );
    assert_eq!(
        client.request(
            "textDocument/documentLink",
            &json!({"textDocument": {"uri": missing_uri}}),
        )["result"],
        json!([])
    );

    open(
        &mut client,
        "definitions:\n  link:\n    type: string\nproperties:\n  uri:\n    $ref: '#/definitions/link'\n",
    );
    let links = client.request(
        "textDocument/documentLink",
        &json!({"textDocument": {"uri": URI}}),
    );
    assert_eq!(
        links["result"],
        json!([{
            "target": format!("{URI}#3,5"),
            "range": {"start": {"line": 5, "character": 11}, "end": {"line": 5, "character": 29}},
        }])
    );
}
