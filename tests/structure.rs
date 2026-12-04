//! Document symbols, folding ranges and selection ranges against the built binary (spec: document-structure).
//! Expected values are what the oracle answers for the same text (tools/parity categories symbols, folding, selection).

mod common;

use common::Client;
use serde_json::{Value, json};

const URI: &str = "file:///work/deploy.yaml";
const TEXT: &str = "a: 1\nb:\n  - x\n  - y: 2\n";

fn open(client: &mut Client, text: &str) {
    client.notify(
        "textDocument/didOpen",
        &json!({"textDocument": {"uri": URI, "languageId": "yaml", "version": 1, "text": text}}),
    );
}

fn hierarchical_client() -> Client {
    Client::spawn_started(
        &json!({"textDocument": {"documentSymbol": {"hierarchicalDocumentSymbolSupport": true}}}),
    )
}

fn result(client: &mut Client, method: &str, params: &Value) -> Value {
    client.request(method, params)["result"].clone()
}

fn position(line: u32, character: u32) -> Value {
    json!({"line": line, "character": character})
}

fn range(from: (u32, u32), to: (u32, u32)) -> Value {
    json!({"start": position(from.0, from.1), "end": position(to.0, to.1)})
}

#[test]
fn the_providers_are_advertised_like_the_oracle() {
    let mut client = Client::spawn(&["--stdio"]);
    let capabilities = client.initialize(&json!({}))["capabilities"].clone();
    assert_eq!(capabilities["documentSymbolProvider"], json!(true));
    assert_eq!(capabilities["foldingRangeProvider"], json!(true));
    assert_eq!(capabilities["selectionRangeProvider"], json!(true));
}

#[test]
fn hierarchical_symbols_for_a_client_that_supports_them() {
    let mut client = hierarchical_client();
    open(&mut client, TEXT);
    let symbols = result(
        &mut client,
        "textDocument/documentSymbol",
        &json!({"textDocument": {"uri": URI}}),
    );
    assert_eq!(
        symbols,
        json!([
            {"name": "a", "kind": 16, "range": range((0, 0), (0, 4)), "selectionRange": range((0, 0), (0, 1)), "children": [], "detail": "1"},
            {"name": "b", "kind": 18, "range": range((1, 0), (4, 0)), "selectionRange": range((1, 0), (1, 1)), "children": [
                {"name": "0", "kind": 15, "range": range((2, 4), (2, 5)), "selectionRange": range((2, 4), (2, 5)), "children": []},
                {"name": "1", "kind": 2, "range": range((3, 4), (4, 0)), "selectionRange": range((3, 4), (4, 0)), "children": [
                    {"name": "y", "kind": 16, "range": range((3, 4), (3, 8)), "selectionRange": range((3, 4), (3, 5)), "children": [], "detail": "2"}
                ]}
            ]}
        ])
    );
}

#[test]
fn flat_symbols_for_a_client_without_hierarchical_support() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, TEXT);
    let symbols = result(
        &mut client,
        "textDocument/documentSymbol",
        &json!({"textDocument": {"uri": URI}}),
    );
    assert_eq!(
        symbols,
        json!([
            {"name": "a", "kind": 16, "location": {"uri": URI, "range": range((0, 0), (0, 4))}, "containerName": ""},
            {"name": "b", "kind": 18, "location": {"uri": URI, "range": range((1, 0), (4, 0))}, "containerName": ""},
            {"name": "y", "kind": 16, "location": {"uri": URI, "range": range((3, 4), (3, 8))}, "containerName": "b"}
        ])
    );
}

#[test]
fn a_document_that_is_not_open_answers_null() {
    let mut client = hierarchical_client();
    for method in ["textDocument/documentSymbol", "textDocument/foldingRange"] {
        let answer = client.request(method, &json!({"textDocument": {"uri": URI}}));
        assert_eq!(answer["result"], Value::Null, "{method}");
    }
}

#[test]
fn the_symbol_limit_truncates_and_notifies_after_two_seconds() {
    let mut client = Client::spawn(&["--stdio"]);
    client.request(
        "initialize",
        &json!({
            "processId": null,
            "rootUri": null,
            "capabilities": {"textDocument": {"documentSymbol": {"hierarchicalDocumentSymbolSupport": true}}},
            "initializationOptions": {"yaml": {"maxItemsComputed": 1}}
        }),
    );
    client.notify("initialized", &json!({}));
    open(&mut client, TEXT);
    let started = std::time::Instant::now();
    let symbols = result(
        &mut client,
        "textDocument/documentSymbol",
        &json!({"textDocument": {"uri": URI}}),
    );
    assert_eq!(symbols.as_array().map(Vec::len), Some(1));
    let note = loop {
        let message = client.recv();
        if message["method"] == "yaml/resultLimitReached" {
            break message;
        }
    };
    assert!(started.elapsed() >= std::time::Duration::from_millis(1500));
    assert_eq!(
        note["params"],
        json!([
            "deploy.yaml: For performance reasons, document symbols have been limited to 1 items."
        ])
    );
}

#[test]
fn folding_ranges_of_mappings_and_sequences() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, TEXT);
    let ranges = result(
        &mut client,
        "textDocument/foldingRange",
        &json!({"textDocument": {"uri": URI}}),
    );
    assert_eq!(
        ranges,
        json!([
            {"startLine": 1, "endLine": 3, "startCharacter": 0, "endCharacter": 8},
            {"startLine": 3, "endLine": 3, "startCharacter": 4, "endCharacter": 8}
        ])
    );
}

#[test]
fn region_folding_is_opt_in_and_shares_the_folding_limit() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "#region outer\nb:\n  - x\n  - z\n# endregion");
    let folding = |client: &mut Client| {
        result(
            client,
            "textDocument/foldingRange",
            &json!({"textDocument": {"uri": URI}}),
        )
    };
    let default = folding(&mut client);
    assert_eq!(
        default,
        json!([{"startLine": 1, "endLine": 3, "startCharacter": 0, "endCharacter": 5}])
    );

    let mut configure = |regions, limit| {
        client.notify(
            "workspace/didChangeConfiguration",
            &json!({"settings": {"yaml": {"folding": {"regions": regions}, "maxItemsComputed": limit}}}),
        );
        folding(&mut client)
    };
    assert_eq!(
        configure(true, 5000),
        json!([default[0], {"startLine": 0, "endLine": 4, "kind": "region"}])
    );
    assert_eq!(configure(true, 1), default);
    assert_eq!(configure(false, 5000), default);
}

#[test]
fn explicit_regions_remain_visible_when_a_collection_fold_crosses_them() {
    let mut client = Client::spawn_started(&json!({}));
    client.notify(
        "workspace/didChangeConfiguration",
        &json!({"settings": {"yaml": {"folding": {"regions": true}}}}),
    );
    open(
        &mut client,
        "top:\n  #region\n  sub:\n    foo: 1\n  #endregion",
    );
    assert_eq!(
        result(
            &mut client,
            "textDocument/foldingRange",
            &json!({"textDocument": {"uri": URI}}),
        ),
        json!([
            {"startLine": 2, "endLine": 3, "startCharacter": 2, "endCharacter": 10},
            {"startLine": 1, "endLine": 4, "kind": "region"}
        ])
    );
}

#[test]
fn selection_ranges_grow_from_the_value_to_the_document() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, TEXT);
    let answer = result(
        &mut client,
        "textDocument/selectionRange",
        &json!({"textDocument": {"uri": URI}, "positions": [position(0, 3)]}),
    );
    assert_eq!(
        answer,
        json!([{
            "range": range((0, 3), (0, 4)),
            "parent": {
                "range": range((0, 0), (0, 4)),
                "parent": {"range": range((0, 0), (3, 8))}
            }
        }])
    );
}
