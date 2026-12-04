//! Document-sync scenarios (spec: document-sync), against the built binary. The server's copy of
//! each document is read with the test-only request `oxyaml/test/document`.

mod common;

use common::Client;
use serde_json::{Value, json};

const URI: &str = "file:///work/a.yaml";

fn open(client: &mut Client, text: &str, version: i32) {
    client.notify(
        "textDocument/didOpen",
        &json!({"textDocument": {"uri": URI, "languageId": "yaml", "version": version, "text": text}}),
    );
}

fn change(client: &mut Client, version: i32, changes: &Value) {
    client.notify(
        "textDocument/didChange",
        &json!({"textDocument": {"uri": URI, "version": version}, "contentChanges": changes}),
    );
}

fn edit(start: (u32, u32), end: (u32, u32), text: &str) -> Value {
    json!({
        "range": {
            "start": {"line": start.0, "character": start.1},
            "end": {"line": end.0, "character": end.1}
        },
        "text": text
    })
}

fn document(client: &mut Client) -> Value {
    client.request("oxyaml/test/document", &json!({"uri": URI}))["result"].clone()
}

fn text(client: &mut Client) -> String {
    document(client)["text"]
        .as_str()
        .expect("an open document")
        .to_owned()
}

#[test]
fn open_stores_the_text_and_version() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "a: 1\n", 3);
    assert_eq!(
        document(&mut client),
        json!({"text": "a: 1\n", "version": 3})
    );
}

#[test]
fn three_incremental_edits_leave_the_clients_text() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "a: 1\nb: 2\n", 1);
    change(&mut client, 2, &json!([edit((0, 3), (0, 4), "10")]));
    change(&mut client, 3, &json!([edit((1, 0), (1, 1), "bee")]));
    change(&mut client, 4, &json!([edit((2, 0), (2, 0), "c: 3\n")]));
    assert_eq!(
        document(&mut client),
        json!({"text": "a: 10\nbee: 2\nc: 3\n", "version": 4})
    );
}

#[test]
fn changes_in_one_notification_apply_in_order() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "abc\n", 1);
    // The second range is relative to the text after the first change.
    change(
        &mut client,
        2,
        &json!([edit((0, 0), (0, 0), "X\n"), edit((1, 0), (1, 1), "Y")]),
    );
    assert_eq!(text(&mut client), "X\nYbc\n");
}

#[test]
fn a_large_batch_of_descending_edits_keeps_the_main_loop_responsive() {
    let mut client = Client::spawn_started(&json!({"textDocument": {"diagnostic": {}}}));
    let before = "item: something\n".repeat(50_000);
    open(&mut client, &before, 1);
    let changes = (40_000..50_000)
        .rev()
        .map(|line| edit((line, 6), (line, 15), "new"))
        .collect::<Vec<_>>();
    change(&mut client, 2, &json!(changes));
    client.send(&json!({
        "jsonrpc": "2.0", "id": 42, "method": "oxyaml/test/document", "params": {"uri": URI}
    }));
    // Generous: catches a quadratic edit path (minutes), not machine speed.
    let response = client
        .recv_within(std::time::Duration::from_secs(30))
        .expect("the main loop applies all edits without quadratic work");
    let expected = "item: something\n".repeat(40_000) + &"item: new\n".repeat(10_000);
    assert_eq!(response["id"], 42);
    assert!(
        response["result"]["text"] == expected,
        "incorrect edited text"
    );
}

#[test]
fn a_batch_handles_crlf_joining_and_reversed_ranges() {
    let mut client = Client::spawn_started(&json!({"textDocument": {"diagnostic": {}}}));
    open(&mut client, "a\rb\r\nc\nd", 1);
    change(
        &mut client,
        2,
        &json!([
            edit((3, 1), (3, 0), "😀"),
            edit((2, 0), (2, 1), "ccc"),
            edit((1, 0), (1, 0), "\n"),
            edit((1, 1), (1, 0), "bee"),
            edit((0, 100), (0, 100), "!"),
        ]),
    );
    assert_eq!(text(&mut client), "a!\r\nbee\r\nccc\n😀");
}

#[test]
fn full_content_change_replaces_the_text() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "old: 1\n", 1);
    change(&mut client, 2, &json!([{"text": "new: 2\n"}]));
    assert_eq!(
        document(&mut client),
        json!({"text": "new: 2\n", "version": 2})
    );
}

#[test]
fn close_forgets_the_text() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "a: 1\n", 1);
    client.notify(
        "textDocument/didClose",
        &json!({"textDocument": {"uri": URI}}),
    );
    assert_eq!(document(&mut client), Value::Null);
}

#[test]
fn edit_after_an_emoji_uses_utf16_columns() {
    let mut client = Client::spawn_started(&json!({"general": {"positionEncodings": ["utf-16"]}}));
    open(&mut client, "a😀b: 1\n", 1);
    // a=0, the emoji is two UTF-16 units (1..3), b=3, ':'=4, ' '=5, '1'=6.
    change(&mut client, 2, &json!([edit((0, 6), (0, 7), "2")]));
    assert_eq!(text(&mut client), "a😀b: 2\n");
}

#[test]
fn utf8_negotiated() {
    let mut client = Client::spawn(&["--stdio"]);
    let result = client.initialize(&json!({"general": {"positionEncodings": ["utf-8", "utf-16"]}}));
    assert_eq!(result["capabilities"]["positionEncoding"], "utf-8");
    client.notify("initialized", &json!({}));
    open(&mut client, "a😀b: 1\n", 1);
    // Byte columns: a=0, the emoji is four bytes (1..5), b=5, ':'=6, ' '=7, '1'=8.
    change(&mut client, 2, &json!([edit((0, 8), (0, 9), "2")]));
    assert_eq!(text(&mut client), "a😀b: 2\n");
}

#[test]
fn stale_change_ignored() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "a: 1\n", 5);
    change(&mut client, 3, &json!([{"text": "stale\n"}]));
    assert_eq!(
        document(&mut client),
        json!({"text": "a: 1\n", "version": 5})
    );
}

#[test]
fn a_change_with_the_same_version_is_applied() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "a: 1\n", 5);
    change(&mut client, 5, &json!([{"text": "same\n"}]));
    assert_eq!(
        document(&mut client),
        json!({"text": "same\n", "version": 5})
    );
}

#[test]
fn opening_an_open_document_replaces_it() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "first\n", 7);
    open(&mut client, "second\n", 1);
    assert_eq!(
        document(&mut client),
        json!({"text": "second\n", "version": 1})
    );
}

#[test]
fn change_for_an_unknown_document_is_ignored_and_the_server_keeps_serving() {
    let mut client = Client::spawn_started(&json!({}));
    change(&mut client, 1, &json!([{"text": "x"}]));
    assert_eq!(document(&mut client), Value::Null);
}

#[test]
fn a_change_without_content_changes_is_ignored() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "a\n", 1);
    change(&mut client, 9, &json!([]));
    assert_eq!(document(&mut client), json!({"text": "a\n", "version": 1}));
}

#[test]
fn positions_clamp_and_reversed_ranges_are_read_the_other_way_round() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "ab\ncd\n", 1);
    // Column past the end of line 0 appends before the break.
    change(&mut client, 2, &json!([edit((0, 99), (0, 99), "!")]));
    assert_eq!(text(&mut client), "ab!\ncd\n");
    // End before start: the range is swapped.
    change(&mut client, 3, &json!([edit((1, 2), (1, 0), "XY")]));
    assert_eq!(text(&mut client), "ab!\nXY\n");
    // A line past the end appends at the end.
    change(&mut client, 4, &json!([edit((50, 0), (50, 0), "z")]));
    assert_eq!(text(&mut client), "ab!\nXY\nz");
}

#[test]
fn crlf_and_lone_cr_are_line_breaks() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "a\r\nb\rc\n", 1);
    change(&mut client, 2, &json!([edit((1, 0), (1, 1), "B")]));
    change(&mut client, 3, &json!([edit((2, 0), (2, 1), "C")]));
    // Column 9 on line 0 stops before the CRLF.
    change(&mut client, 4, &json!([edit((0, 9), (0, 9), "!")]));
    assert_eq!(text(&mut client), "a!\r\nB\rC\n");
}

#[test]
fn a_column_inside_a_surrogate_pair_snaps_to_the_character_start() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "😀x\n", 1);
    change(&mut client, 2, &json!([edit((0, 1), (0, 1), "<")]));
    assert_eq!(text(&mut client), "<😀x\n");
}
