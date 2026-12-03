//! Key completion cases translated from `/home/marwan/yls-src/test/autoCompletion.test.ts` and
//! `autoCompletionFix.test.ts`.

mod common;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use common::Client;
use serde_json::{Value, json};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

#[test]
fn completion_provider_matches_yls_option_shape() {
    let mut client = Client::spawn(&["--stdio"]);
    let result = client.initialize(&json!({}));
    assert_eq!(
        result["capabilities"]["completionProvider"],
        json!({"resolveProvider": false})
    );
}

struct Fixture {
    dir: PathBuf,
    schema_uri: String,
    document_uri: String,
}

impl Fixture {
    fn new(schema: &Value) -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "oxyaml-completion-test-{}-{id}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create completion fixture directory");
        let schema_path = dir.join("schema.json");
        std::fs::write(&schema_path, schema.to_string()).expect("write completion schema");
        let schema_uri = format!("file://{}", schema_path.display());
        let document_uri = format!("file://{}", dir.join("document.yaml").display());
        Self {
            dir,
            schema_uri,
            document_uri,
        }
    }

    fn client(&self, content: &str) -> Client {
        self.client_with_settings(
            content,
            json!({}),
            Value::Null,
            Value::Null,
            common::editor_capabilities(),
        )
    }

    fn client_without_schema(&self, content: &str) -> Client {
        let mut client = Client::spawn_started(&common::editor_capabilities());
        client.notify(
            "workspace/didChangeConfiguration",
            &json!({"settings": {"yaml": {"schemaStore": {"enable": false}}}}),
        );
        client.notify(
            "textDocument/didOpen",
            &json!({"textDocument": {
                "uri": self.document_uri,
                "languageId": "yaml",
                "version": 1,
                "text": content
            }}),
        );
        client
    }

    fn client_with_settings(
        &self,
        content: &str,
        yaml_extra: Value,
        yaml_editor: Value,
        editor: Value,
        capabilities: Value,
    ) -> Client {
        let mut client = Client::spawn_started(&capabilities);
        let mut yaml = json!({
            "schemas": {self.schema_uri.clone(): "*.yaml"},
            "schemaStore": {"enable": false}
        });
        if let (Value::Object(target), Value::Object(extra)) = (&mut yaml, yaml_extra) {
            target.extend(extra);
        }
        client.notify(
            "workspace/didChangeConfiguration",
            &json!({"settings": {
                "yaml": yaml,
                "[yaml]": yaml_editor,
                "editor": editor
            }}),
        );
        client.notify(
            "textDocument/didOpen",
            &json!({"textDocument": {
                "uri": self.document_uri,
                "languageId": "yaml",
                "version": 1,
                "text": content
            }}),
        );
        client
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn completion(client: &mut Client, uri: &str, line: u32, character: u32) -> Value {
    let response = client.request(
        "textDocument/completion",
        &json!({
            "textDocument": {"uri": uri},
            "position": {"line": line, "character": character}
        }),
    );
    assert!(
        response.get("error").is_none(),
        "completion request failed: {response}"
    );
    response["result"].clone()
}

#[test]
fn empty_root_property_matches_yls_item() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {"name": {"type": "string"}}
    }));
    let mut client = fixture.client("");
    assert_eq!(
        completion(&mut client, &fixture.document_uri, 0, 0),
        json!({
            "isIncomplete": false,
            "items": [{
                "label": "name",
                "kind": 10,
                "insertText": "name: ",
                "insertTextFormat": 2,
                "documentation": "",
                "textEdit": {
                    "newText": "name: ",
                    "range": {
                        "start": {"line": 0, "character": 0},
                        "end": {"line": 0, "character": 0}
                    }
                }
            }]
        })
    );
}

#[test]
fn partial_root_key_replaces_only_the_typed_key() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {"name": {"type": "string"}}
    }));
    let mut client = fixture.client("na");
    assert_eq!(
        completion(&mut client, &fixture.document_uri, 0, 2),
        json!({
            "isIncomplete": false,
            "items": [{
                "label": "name",
                "kind": 10,
                "insertText": "name: ",
                "insertTextFormat": 2,
                "documentation": "",
                "textEdit": {
                    "newText": "name: ",
                    "range": {
                        "start": {"line": 0, "character": 0},
                        "end": {"line": 0, "character": 2}
                    }
                }
            }]
        })
    );
}

#[test]
fn existing_key_with_a_colon_keeps_its_value() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {"name": {"type": "string"}}
    }));
    let mut client = fixture.client("name: existing");
    let result = completion(&mut client, &fixture.document_uri, 0, 0);
    assert_eq!(result["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(result["items"][0]["label"], json!("name"));
    assert_eq!(result["items"][0]["insertText"], json!("name"));
}

#[test]
fn nested_partial_key_omits_the_existing_sibling() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {"scripts": {
            "type": "object",
            "properties": {
                "sample": {"type": "string", "enum": ["test"]},
                "myOtherSample": {"type": "string", "enum": ["test"]}
            }
        }}
    }));
    let mut client = fixture.client("scripts:\n  sample: test\n  myOther");
    let result = completion(&mut client, &fixture.document_uri, 2, 7);
    assert_eq!(result["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        result["items"][0],
        json!({
            "label": "myOtherSample",
            "kind": 10,
            "insertText": "myOtherSample: ${1:test}",
            "insertTextFormat": 2,
            "documentation": "",
            "textEdit": {
                "newText": "myOtherSample: ${1:test}",
                "range": {
                    "start": {"line": 2, "character": 2},
                    "end": {"line": 2, "character": 9}
                }
            }
        })
    );
}

#[test]
fn array_dash_without_a_space_adds_one_in_the_insert_text() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {"authors": {
            "type": "array",
            "items": {"type": "object", "properties": {"name": {"type": "string"}}}
        }}
    }));
    let mut client = fixture.client("authors:\n  -");
    let result = completion(&mut client, &fixture.document_uri, 1, 3);
    assert_eq!(result["items"][0]["insertText"], json!(" name: "));
    assert_eq!(
        result["items"][0]["textEdit"]["range"],
        json!({
            "start": {"line": 1, "character": 3},
            "end": {"line": 1, "character": 3}
        })
    );
}

#[test]
fn array_dash_with_a_space_does_not_add_an_extra_space() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {"authors": {
            "type": "array",
            "items": {"type": "object", "properties": {"name": {"type": "string"}}}
        }}
    }));
    let mut client = fixture.client("authors:\n  - ");
    let result = completion(&mut client, &fixture.document_uri, 1, 4);
    assert_eq!(result["items"][0]["insertText"], json!("name: "));
    assert_eq!(
        result["items"][0]["textEdit"]["range"],
        json!({
            "start": {"line": 1, "character": 4},
            "end": {"line": 1, "character": 4}
        })
    );
}

#[test]
fn nested_map_under_array_matches_auto_completion_fix_case() {
    let fixture = Fixture::new(&json!({
        "type": "array",
        "items": {
            "type": "object",
            "properties": {"from": {
                "type": "object",
                "properties": {"foo": {"type": "boolean"}}
            }}
        }
    }));
    let mut client = fixture.client("- from:\n    ");
    let result = completion(&mut client, &fixture.document_uri, 1, 3);
    assert_eq!(
        result,
        json!({
            "isIncomplete": false,
            "items": [{
                "insertText": "foo: ",
                "label": "foo",
                "insertTextFormat": 2,
                "kind": 10,
                "textEdit": {
                    "newText": "foo: ",
                    "range": {
                        "start": {"line": 1, "character": 3},
                        "end": {"line": 1, "character": 4}
                    }
                },
                "documentation": ""
            }]
        })
    );
}

#[test]
fn array_object_completion_omits_the_existing_property() {
    let fixture = Fixture::new(&json!({
        "type": "array",
        "items": {
            "type": "object",
            "properties": {
                "prop1": {"type": "string"},
                "prop2": {"type": "string"},
                "prop3": {"type": "string"}
            }
        }
    }));
    let mut client = fixture.client("- prop1: a\n    ");
    let result = completion(&mut client, &fixture.document_uri, 1, 3);
    assert_eq!(
        result,
        json!({
            "isIncomplete": false,
            "items": [
                {
                    "insertText": "prop2: ",
                    "label": "prop2",
                    "insertTextFormat": 2,
                    "kind": 10,
                    "textEdit": {
                        "newText": "prop2: ",
                        "range": {
                            "start": {"line": 1, "character": 3},
                            "end": {"line": 1, "character": 4}
                        }
                    },
                    "documentation": ""
                },
                {
                    "insertText": "prop3: ",
                    "label": "prop3",
                    "insertTextFormat": 2,
                    "kind": 10,
                    "textEdit": {
                        "newText": "prop3: ",
                        "range": {
                            "start": {"line": 1, "character": 3},
                            "end": {"line": 1, "character": 4}
                        }
                    },
                    "documentation": ""
                }
            ]
        })
    );
}

#[test]
fn partial_flow_mapping_key_uses_the_matching_property() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {"name": {"type": "string"}}
    }));
    let mut client = fixture.client("{na}");
    let result = completion(&mut client, &fixture.document_uri, 0, 3);
    assert_eq!(result["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(result["items"][0]["label"], json!("name"));
    assert_eq!(
        result["items"][0]["textEdit"]["range"]["start"]["character"],
        1
    );
    assert_eq!(
        result["items"][0]["textEdit"]["range"]["end"]["character"],
        3
    );
}

#[test]
fn partial_key_with_trailing_spaces_replaces_the_spaces_too() {
    let fixture = Fixture::new(&json!({
        "properties": {"name": {"const": "my name"}}
    }));
    let mut client = fixture.client("na  ");
    let result = completion(&mut client, &fixture.document_uri, 0, 2);
    assert_eq!(result["items"][0]["label"], json!("name"));
    assert_eq!(result["items"][0]["insertText"], json!("name: my name"));
    assert_eq!(
        result["items"][0]["textEdit"]["range"]["end"]["character"],
        4
    );
}

#[test]
fn partial_key_with_trailing_spaces_and_newline_replaces_the_line_break_range() {
    let fixture = Fixture::new(&json!({
        "properties": {"name": {"const": "my name"}}
    }));
    let mut client = fixture.client("na  \n");
    let result = completion(&mut client, &fixture.document_uri, 0, 2);
    assert_eq!(result["items"][0]["label"], json!("name"));
    assert_eq!(
        result["items"][0]["textEdit"]["range"]["end"]["character"],
        5
    );
}

#[test]
fn partial_key_with_leading_and_trailing_spaces_starts_at_the_cursor() {
    let fixture = Fixture::new(&json!({
        "properties": {"name": {"const": "my name"}}
    }));
    let mut client = fixture.client("  na  ");
    let result = completion(&mut client, &fixture.document_uri, 0, 2);
    assert_eq!(result["items"][0]["label"], json!("name"));
    assert_eq!(
        result["items"][0]["textEdit"]["range"]["start"]["character"],
        2
    );
    assert_eq!(
        result["items"][0]["textEdit"]["range"]["end"]["character"],
        4
    );
}

#[test]
fn unknown_property_names_suggest_the_documented_placeholder() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "additionalProperties": true,
        "propertyNames": {"title": "property", "description": "Property Description"}
    }));
    let capabilities = json!({
        "textDocument": {"completion": {"completionItem": {
            "snippetSupport": true,
            "documentationFormat": ["markdown", "plaintext"]
        }}}
    });
    let mut client =
        fixture.client_with_settings("", json!({}), Value::Null, Value::Null, capabilities);
    let result = completion(&mut client, &fixture.document_uri, 0, 0);
    assert_eq!(result["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(result["items"][0]["insertText"], json!("${1:property}: "));
    assert_eq!(
        result["items"][0]["documentation"],
        json!({"kind": "markdown", "value": "Property Description"})
    );
}

#[test]
fn optional_default_properties_are_omitted_from_a_disabled_default_skeleton() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {"scripts": {
            "type": "object",
            "properties": {
                "sample": {"type": "string", "default": "test"},
                "objectSample": {"type": "object"}
            }
        }}
    }));
    let mut client = fixture.client_with_settings(
        "",
        json!({"disableDefaultProperties": true}),
        Value::Null,
        Value::Null,
        common::editor_capabilities(),
    );
    let result = completion(&mut client, &fixture.document_uri, 0, 0);
    assert_eq!(result["items"][0]["insertText"], json!("scripts:\n  "));
}

#[test]
fn required_properties_remain_in_a_disabled_default_skeleton() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {"scripts": {
            "type": "object",
            "properties": {
                "sample": {"type": "string", "default": "test"},
                "objectSample": {"type": "object"}
            },
            "required": ["sample", "objectSample"]
        }}
    }));
    let mut client = fixture.client_with_settings(
        "",
        json!({"disableDefaultProperties": true}),
        Value::Null,
        Value::Null,
        common::editor_capabilities(),
    );
    let result = completion(&mut client, &fixture.document_uri, 0, 0);
    assert_eq!(
        result["items"][0]["insertText"],
        json!("scripts:\n  sample: ${1:test}\n  objectSample:\n    $2")
    );
}

#[test]
fn parent_skeleton_selected_first_returns_the_required_object() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "title": "Manifest",
        "properties": {
            "kind": {"type": "string"},
            "name": {"type": "string"}
        },
        "required": ["kind", "name"]
    }));
    let mut client = fixture.client_with_settings(
        "",
        json!({"suggest": {"parentSkeletonSelectedFirst": true}}),
        Value::Null,
        Value::Null,
        common::editor_capabilities(),
    );
    let result = completion(&mut client, &fixture.document_uri, 0, 0);
    assert_eq!(result["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(result["items"][0]["label"], json!("Manifest"));
    assert_eq!(result["items"][0]["kind"], json!(7));
    assert_eq!(
        result["items"][0]["insertText"],
        json!("kind: $1\nname: $2")
    );
}

#[test]
fn completion_off_returns_an_empty_list() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {"name": {"type": "string"}}
    }));
    let mut client = fixture.client_with_settings(
        "",
        json!({"completion": false}),
        Value::Null,
        Value::Null,
        common::editor_capabilities(),
    );
    assert_eq!(
        completion(&mut client, &fixture.document_uri, 0, 0),
        json!({"isIncomplete": false, "items": []})
    );
}

#[test]
fn empty_document_without_a_schema_suggests_an_inline_schema() {
    let fixture = Fixture::new(&json!({"type": "object"}));
    let mut client = fixture.client_without_schema("");
    assert_eq!(
        completion(&mut client, &fixture.document_uri, 0, 0),
        json!({
            "isIncomplete": false,
            "items": [{
                "kind": 1,
                "label": "Inline schema",
                "insertText": "# yaml-language-server: $schema=",
                "insertTextFormat": 1
            }]
        })
    );
}

#[test]
fn plain_text_clients_do_not_receive_snippet_placeholders() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {"name": {"type": "string"}}
    }));
    let mut client = fixture.client_with_settings(
        "",
        json!({}),
        Value::Null,
        Value::Null,
        json!({"textDocument": {"completion": {"completionItem": {"snippetSupport": false}}}}),
    );
    let result = completion(&mut client, &fixture.document_uri, 0, 0);
    assert_eq!(result["items"][0]["insertText"], json!("name: "));
    assert_eq!(result["items"][0]["insertTextFormat"], json!(1));
}

#[test]
fn plain_text_clients_get_all_parent_tabstops_removed() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "title": "Manifest",
        "properties": {
            "one": {"type": "string"},
            "two": {"type": "string"},
            "three": {"type": "string"}
        },
        "required": ["one", "two", "three"]
    }));
    let mut client = fixture.client_with_settings(
        "",
        json!({}),
        Value::Null,
        Value::Null,
        json!({"textDocument": {"completion": {"completionItem": {"snippetSupport": false}}}}),
    );
    let result = completion(&mut client, &fixture.document_uri, 0, 0);
    let parent = result["items"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["kind"] == 7))
        .expect("required parent skeleton");
    assert_eq!(parent["insertText"], json!("one: \ntwo: \nthree: "));
    assert_eq!(parent["insertTextFormat"], json!(1));
}

#[test]
fn configured_tab_size_indents_nested_required_properties() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {"spec": {
            "type": "object",
            "properties": {"name": {"type": "string"}},
            "required": ["name"]
        }}
    }));
    let mut client = fixture.client_with_settings(
        "",
        json!({}),
        json!({"editor.tabSize": 4}),
        json!({"detectIndentation": false}),
        common::editor_capabilities(),
    );
    let result = completion(&mut client, &fixture.document_uri, 0, 0);
    assert_eq!(result["items"][0]["insertText"], json!("spec:\n    name: "));
}
