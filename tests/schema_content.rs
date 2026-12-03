//! Schemas from `yaml.schemas` (spec: schema-association, schema-loading), against the built binary: a schema file, and
//! a schema URL that the client serves through `vscode/content` after `yaml/registerContentRequest`.

mod common;

use common::{Client, QUIET};
use serde_json::{Value, json};
use std::path::Path;
use url::Url;

const URI: &str = "file:///work/ci/a.yaml";
const SCHEMA: &str = r#"{"type": "object", "properties": {"a": {"type": "string"}}}"#;
const CONTENT_URL: &str = "https://example.com/schemas/ci.json";

/// `vscode-uri`'s `URI.file(path).toString()` spelling for a native path.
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

/// `vscode-uri`'s `URI.parse(uri).fsPath` spelling, including its lowercase Windows drive.
fn vscode_fs_path(path: &Path) -> String {
    let path = path.to_string_lossy().into_owned();
    if cfg!(windows) {
        format!("{}{}", path[..1].to_ascii_lowercase(), &path[1..])
    } else {
        path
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
    answer_yaml(client, &json!({"schemas": schemas}));
}

fn answer_yaml(client: &mut Client, yaml: &Value) {
    let request = next_request(client, "workspace/configuration");
    let mut yaml = yaml.clone();
    yaml["schemaStore"] = json!({"enable": false});
    client.respond(&request, &json!([yaml, {}, {}, {}]));
}

/// A schema file in a fresh temp dir, and its `file:` URI. The dir is not removed on a failed assertion.
fn schema_file(name: &str, content: &str) -> (std::path::PathBuf, String) {
    let dir = std::env::temp_dir().join(format!("oxyaml-schema-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("s.json");
    std::fs::write(&path, content).expect("schema file");
    let uri = vscode_file_uri(&path);
    (dir, uri)
}

/// Opens `text` with `yaml` as the settings and returns the diagnostics published for it.
fn diagnostics_with(yaml: &Value, text: &str) -> Value {
    let mut client = Client::spawn_started(&json!({"workspace": {"configuration": true}}));
    answer_yaml(&mut client, yaml);
    open(&mut client, URI, text);
    published(&client)["diagnostics"].clone()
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
    let schema_uri = vscode_file_uri(&schema);

    let mut client = Client::spawn_started(&json!({"workspace": {"configuration": true}}));
    open(&mut client, URI, "a: 1\n");
    // nothing is published with the defaults while the settings are on their way
    let pull = next_request(&client, "workspace/configuration");
    assert!(client.recv_within(QUIET).is_none());
    client.respond(
        &pull,
        &json!([{"schemas": {schema_uri.clone(): "ci/*.yaml"}, "schemaStore": {"enable": false}}, {}, {}, {}]),
    );
    let diagnostics = published(&client)["diagnostics"].clone();
    assert_eq!(
        diagnostics[0]["message"],
        "Incorrect type. Expected \"string\"."
    );
    assert_eq!(diagnostics[0]["data"]["schemaUri"], json!([schema_uri]));
    std::fs::remove_dir_all(&dir).expect("clean up");
}

/// Expected values of this and the next tests: what the oracle published for the same settings and text.
#[test]
fn a_missing_schema_file_is_reported_as_unloadable() {
    let diagnostics = diagnostics_with(
        &json!({"schemas": {"file:///nonexistent/s.json": "ci/*.yaml"}}),
        "a: 1\n",
    );
    assert_eq!(
        diagnostics,
        json!([{
            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}},
            "message": "Unable to load schema from '/nonexistent/s.json': No content.",
            "severity": 1,
            "code": 65536,
            "source": "YAML",
            "relatedInformation": [{
                "location": {"uri": "file:///nonexistent/s.json", "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}}},
                "message": "Unable to load schema from '/nonexistent/s.json': No content."
            }]
        }])
    );
}

#[test]
fn an_invalid_schema_is_reported_with_the_meta_schema_errors() {
    let (dir, uri) = schema_file(
        "invalid",
        r#"{"$schema": "http://json-schema.org/draft-07/schema#", "type": "number", "exclusiveMinimum": true}"#,
    );
    let diagnostics = diagnostics_with(&json!({"schemas": {uri.clone(): "ci/*.yaml"}}), "a: 1\n");
    let path = vscode_fs_path(&dir.join("s.json"));
    let message = format!("Schema '{path}' is not valid: \n/exclusiveMinimum : must be number");
    assert_eq!(diagnostics.as_array().map(Vec::len), Some(1));
    assert_eq!(diagnostics[0]["message"], message);
    assert_eq!(diagnostics[0]["code"], 65536);
    assert_eq!(diagnostics[0]["severity"], 1);
    assert_eq!(diagnostics[0]["source"], "YAML");
    assert_eq!(diagnostics[0]["relatedInformation"][0]["message"], message);
    assert_eq!(
        diagnostics[0]["relatedInformation"][0]["location"]["uri"],
        uri
    );
    std::fs::remove_dir_all(dir).expect("clean up");
}

#[test]
fn disable_additional_properties_forbids_unknown_properties() {
    let (dir, uri) = schema_file("dap", SCHEMA);
    let schemas = json!({uri.clone(): "ci/*.yaml"});
    let text = "a: x\nb: 1\n";
    assert_eq!(
        diagnostics_with(&json!({"schemas": schemas}), text),
        json!([])
    );
    assert_eq!(
        diagnostics_with(
            &json!({"schemas": schemas, "disableAdditionalProperties": false}),
            text
        ),
        json!([])
    );
    assert_eq!(
        diagnostics_with(
            &json!({"schemas": schemas, "disableAdditionalProperties": true}),
            text
        ),
        json!([{
            "range": {"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 1}},
            "message": "Property b is not allowed.",
            "severity": 1,
            "code": 513,
            "source": format!("yaml-schema: {uri}"),
            "data": {"schemaUri": [uri]}
        }])
    );
    std::fs::remove_dir_all(dir).expect("clean up");
}

#[test]
fn validate_false_hides_schema_diagnostics() {
    let (dir, uri) = schema_file("validate", SCHEMA);
    let schemas = json!({uri.clone(): "ci/*.yaml"});
    let on = diagnostics_with(&json!({"schemas": schemas, "validate": true}), "a: 1\n");
    assert_eq!(on[0]["message"], "Incorrect type. Expected \"string\".");
    let off = diagnostics_with(&json!({"schemas": schemas, "validate": false}), "a: 1\n");
    assert_eq!(off, json!([]));
    std::fs::remove_dir_all(dir).expect("clean up");
}
