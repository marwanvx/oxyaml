//! Schemas from `yaml.schemas` (spec: schema-association, schema-loading), against the built binary: a schema file, and
//! a schema URL that the client serves through `vscode/content` after `yaml/registerContentRequest`.

mod common;

use common::{Client, QUIET};
use serde_json::{Value, json};

const URI: &str = "file:///work/ci/a.yaml";
const SCHEMA: &str = r#"{"type": "object", "properties": {"a": {"type": "string"}}}"#;
const CONTENT_URL: &str = "https://example.com/schemas/ci.json";

fn next_request(client: &Client, method: &str) -> Value {
    loop {
        let message = client.recv();
        if message["method"] == method && message.get("id").is_some() {
            return message;
        }
    }
}

fn published(client: &Client) -> Value {
    loop {
        let message = client.recv();
        if message["method"] == "textDocument/publishDiagnostics" {
            return message["params"].clone();
        }
    }
}

fn open(client: &mut Client, uri: &str, text: &str) {
    client.notify(
        "textDocument/didOpen",
        &json!({"textDocument": {"uri": uri, "languageId": "yaml", "version": 1, "text": text}}),
    );
}

/// A client that pulls settings and answers with `yaml.schemas` = `schemas`.
fn configured(schemas: &Value) -> Client {
    let mut client = Client::spawn_started(&json!({"workspace": {"configuration": true}}));
    answer_pull(&mut client, schemas);
    client
}

fn answer_pull(client: &mut Client, schemas: &Value) {
    let request = next_request(client, "workspace/configuration");
    client.respond(&request, &json!([{"schemas": schemas}, {}, {}, {}]));
}

#[test]
fn schema_served_by_the_client_through_vscode_content() {
    let mut client = configured(&json!({CONTENT_URL: ["ci/*.yaml"]}));
    client.notify("yaml/registerContentRequest", &json!({}));
    open(&mut client, URI, "a: 1\n");
    let request = next_request(&client, "vscode/content");
    assert_eq!(request["params"], json!([CONTENT_URL]));
    client.respond(&request, &json!(SCHEMA));
    let params = published(&client);
    assert_eq!(params["uri"], URI);
    assert_eq!(
        params["diagnostics"],
        json!([{
            "code": 0,
            "data": {"schemaUri": [CONTENT_URL]},
            "message": "Incorrect type. Expected \"string\".",
            "range": {"start": {"line": 0, "character": 3}, "end": {"line": 0, "character": 4}},
            "severity": 1,
            "source": format!("yaml-schema: {CONTENT_URL}")
        }])
    );
    // the schema is loaded once: a second file does not ask again
    open(&mut client, "file:///work/ci/b.yaml", "a: 2\n");
    let second = published(&client);
    assert_eq!(second["uri"], "file:///work/ci/b.yaml");
    assert_eq!(
        second["diagnostics"][0]["message"],
        "Incorrect type. Expected \"string\"."
    );
}

#[test]
fn a_content_error_is_reported_as_an_unloadable_schema() {
    let mut client = configured(&json!({CONTENT_URL: ["ci/*.yaml"]}));
    client.notify("yaml/registerContentRequest", &json!({}));
    open(&mut client, URI, "a: 1\n");
    let request = next_request(&client, "vscode/content");
    client.respond_error(&request, "offline");
    let diagnostics = published(&client)["diagnostics"].clone();
    assert_eq!(
        diagnostics[0]["message"],
        format!("Unable to load schema from '{CONTENT_URL}': offline.")
    );
    assert_eq!(diagnostics[0]["severity"], 1);
}

#[test]
fn a_client_that_never_answers_blocks_neither_the_loop_nor_the_exit() {
    let mut client = configured(&json!({CONTENT_URL: ["ci/*.yaml"]}));
    client.notify("yaml/registerContentRequest", &json!({}));
    open(&mut client, URI, "a: 1\n");
    let _unanswered = next_request(&client, "vscode/content");
    // the main loop and the other workers keep serving
    open(&mut client, "file:///work/other/c.yaml", "a: [\n");
    assert_eq!(published(&client)["uri"], "file:///work/other/c.yaml");
    assert_eq!(client.shutdown()["result"], Value::Null);
    client.exit();
    assert_eq!(client.wait_exit().code, Some(0));
}

#[test]
fn diagnostics_wait_for_the_first_settings_pull() {
    let dir = std::env::temp_dir().join(format!("oxyaml-schema-content-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let schema = dir.join("ci schema.json");
    std::fs::write(&schema, SCHEMA).expect("schema file");
    let schema_uri = format!("file://{}", schema.to_string_lossy().replace(' ', "%20"));

    let mut client = Client::spawn_started(&json!({"workspace": {"configuration": true}}));
    open(&mut client, URI, "a: 1\n");
    // nothing is published with the defaults while the settings are on their way
    let pull = next_request(&client, "workspace/configuration");
    assert!(client.recv_within(QUIET).is_none());
    client.respond(
        &pull,
        &json!([{"schemas": {schema_uri.clone(): "ci/*.yaml"}}, {}, {}, {}]),
    );
    let diagnostics = published(&client)["diagnostics"].clone();
    assert_eq!(
        diagnostics[0]["message"],
        "Incorrect type. Expected \"string\"."
    );
    assert_eq!(diagnostics[0]["data"]["schemaUri"], json!([schema_uri]));
    std::fs::remove_dir_all(&dir).expect("clean up");
}
