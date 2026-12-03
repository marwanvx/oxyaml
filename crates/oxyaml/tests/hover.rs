//! `textDocument/hover` integration tests against the built `oxyaml` binary.

mod common;

use common::{Client, configuration_capabilities};
use serde_json::{Value, json};

const URI: &str = "file:///work/deploy.yaml";

fn open(client: &mut Client, uri: &str, text: &str) {
    client.notify(
        "textDocument/didOpen",
        &json!({"textDocument": {"uri": uri, "languageId": "yaml", "version": 1, "text": text}}),
    );
}

#[test]
fn hover_provider_is_advertised_like_the_oracle() {
    let mut client = Client::spawn(&["--stdio"]);
    let capabilities = client.initialize(&json!({}))["capabilities"].clone();
    assert_eq!(capabilities["hoverProvider"], json!(true));
}

#[test]
fn hover_for_unopened_document_or_disabled_setting_returns_null() {
    let mut client = Client::spawn_started(&json!({}));
    let res = client.request(
        "textDocument/hover",
        &json!({"textDocument": {"uri": URI}, "position": {"line": 0, "character": 0}}),
    );
    assert_eq!(res["result"], Value::Null);

    client.notify(
        "workspace/didChangeConfiguration",
        &json!({"settings": {"yaml": {"hover": false}}}),
    );
    open(&mut client, URI, "a: 1\n");
    let res = client.request(
        "textDocument/hover",
        &json!({"textDocument": {"uri": URI}, "position": {"line": 0, "character": 0}}),
    );
    assert_eq!(res["result"], Value::Null);
}

#[test]
fn hover_returns_schema_markdown_and_anchor_content() {
    let dir = std::env::temp_dir().join(format!("oxyaml-hover-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let schema_path = dir.join("schema.json");
    std::fs::write(
        &schema_path,
        r#"{"type":"object","properties":{"replicas":{"type":"integer","description":"Number of desired pods."}}}"#,
    )
    .expect("write schema");
    let schema_uri = format!("file://{}", schema_path.display());

    let mut client = Client::spawn_started(&json!({}));
    client.notify(
        "workspace/didChangeConfiguration",
        &json!({"settings": {"yaml": {"schemas": {schema_uri.clone(): "*.yaml"}, "schemaStore": {"enable": false}}}}),
    );
    open(&mut client, URI, "replicas: 3\n");
    let res = client.request(
        "textDocument/hover",
        &json!({"textDocument": {"uri": URI}, "position": {"line": 0, "character": 2}}),
    );
    // yls lowercases Windows file paths in the source link.
    let result = if cfg!(windows) {
        let mut r = res["result"].clone();
        r["contents"]["value"] = Value::from(
            r["contents"]["value"]
                .as_str()
                .unwrap_or_default()
                .to_lowercase(),
        );
        r
    } else {
        res["result"].clone()
    };
    let schema_uri = if cfg!(windows) {
        schema_uri.to_lowercase()
    } else {
        schema_uri
    };
    assert_eq!(
        result,
        json!({
            "contents": {
                "kind": "markdown",
                "value": format!("Number of desired pods.\n\nSource: [schema.json]({schema_uri})")
            },
            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 8}}
        })
    );

    client.notify(
        "workspace/didChangeConfiguration",
        &json!({"settings": {"yaml": {"hoverSchemaSource": false}}}),
    );
    let res_no_src = client.request(
        "textDocument/hover",
        &json!({"textDocument": {"uri": URI}, "position": {"line": 0, "character": 2}}),
    );
    assert_eq!(
        res_no_src["result"]["contents"]["value"],
        json!("Number of desired pods.")
    );

    // Anchor hover on `<<: *base`
    let anchor_uri = "file:///work/anchors.yaml";
    open(&mut client, anchor_uri, "base: &base\n  x: 1\nuse: *base\n");
    let anchor_res = client.request(
        "textDocument/hover",
        &json!({"textDocument": {"uri": anchor_uri}, "position": {"line": 2, "character": 6}}),
    );
    assert_eq!(
        anchor_res["result"]["contents"]["value"],
        json!("```yaml\nx: 1\n\n```")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

fn hover_spacing(case: &str, yaml_editor: &Value) -> [String; 3] {
    let path = std::env::temp_dir().join(format!(
        "oxyaml-hover-spacing-{case}-{}.json",
        std::process::id()
    ));
    std::fs::write(
        &path,
        r#"{"type":"object","properties":{
            "Checks":{"description":"First sentence.  Second sentence."},
            "key":{"title":"Pipeline","description":"First line.\n  Indented line."},
            "value":{"anyOf":[{"type":"string"},{"type":"boolean"},{"type":"number"},{"type":"null"}]}
        }}"#,
    )
    .expect("write schema");
    let schema_uri = url::Url::from_file_path(&path).expect("absolute schema path");
    let mut client = Client::spawn_started(&configuration_capabilities());
    let pull = client.recv();
    assert_eq!(pull["method"], "workspace/configuration");
    client.respond(
        &pull,
        &json!([
            {
                "validate": false,
                "hoverSchemaSource": false,
                "schemaStore": {"enable": false},
                "schemas": {schema_uri.as_str(): "*.yaml"}
            },
            {},
            yaml_editor,
            {"tabSize": 2, "insertSpaces": true}
        ]),
    );
    open(&mut client, URI, "Checks: foo\nkey: id\nvalue: custom");
    let values = [0, 1, 2].map(|line| {
        client.request(
            "textDocument/hover",
            &json!({"textDocument": {"uri": URI}, "position": {"line": line, "character": 2}}),
        )["result"]["contents"]["value"]
            .clone()
    });
    std::fs::remove_file(path).expect("remove schema");
    values.map(|value| value.as_str().expect("hover markdown").to_owned())
}

#[test]
fn hover_preserves_spacing_with_only_a_global_tab_size() {
    assert_eq!(
        hover_spacing("global", &json!({})),
        [
            "First sentence.  Second sentence.",
            "#### Pipeline\n\nFirst line.\n\n  Indented line.",
            "####  ||  || \n\n ||  || ",
        ]
    );
}

#[test]
fn hover_escapes_spacing_with_a_yaml_tab_size() {
    assert_eq!(
        hover_spacing("yaml", &json!({"editor.tabSize": 2})),
        [
            "First sentence.&emsp;Second sentence.",
            "#### Pipeline\n\nFirst line.\n\n&emsp;Indented line.",
            "####  ||&emsp;|| \n\n ||  || ",
        ]
    );
}
