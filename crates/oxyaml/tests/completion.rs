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
            &Value::Null,
            &Value::Null,
            &common::editor_capabilities(),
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
        yaml_editor: &Value,
        editor: &Value,
        capabilities: &Value,
    ) -> Client {
        let mut client = Client::spawn_started(capabilities);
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
        fixture.client_with_settings("", json!({}), &Value::Null, &Value::Null, &capabilities);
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
        &Value::Null,
        &Value::Null,
        &common::editor_capabilities(),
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
        &Value::Null,
        &Value::Null,
        &common::editor_capabilities(),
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
        &Value::Null,
        &Value::Null,
        &common::editor_capabilities(),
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
        &Value::Null,
        &Value::Null,
        &common::editor_capabilities(),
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
        &Value::Null,
        &Value::Null,
        &json!({"textDocument": {"completion": {"completionItem": {"snippetSupport": false}}}}),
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
        &Value::Null,
        &Value::Null,
        &json!({"textDocument": {"completion": {"completionItem": {"snippetSupport": false}}}}),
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
        &json!({"editor.tabSize": 4}),
        &json!({"detectIndentation": false}),
        &common::editor_capabilities(),
    );
    let result = completion(&mut client, &fixture.document_uri, 0, 0);
    assert_eq!(result["items"][0]["insertText"], json!("spec:\n    name: "));
}

#[test]
fn blank_line_uses_cursor_indentation_to_select_the_mapping() {
    let fixture = Fixture::new(&json!({
        "properties": {
            "rootKey": {"type": "string"},
            "outer": {
                "properties": {
                    "old": {"type": "string"},
                    "nestedKey": {"type": "string"}
                }
            }
        }
    }));
    let mut client = fixture.client("outer:\n  old: yes\n  \n");
    let nested = completion(&mut client, &fixture.document_uri, 2, 2);
    assert_eq!(
        nested["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| &item["label"])
            .collect::<Vec<_>>(),
        [json!("nestedKey")].iter().collect::<Vec<_>>()
    );
    let root = completion(&mut client, &fixture.document_uri, 3, 0);
    assert_eq!(root["items"][0]["label"], "rootKey");
    assert_eq!(root["items"].as_array().unwrap().len(), 1);
}

#[test]
fn property_names_collect_candidates_across_schema_combinators() {
    // autoCompletionFix.test.ts: propertyNames alternatives and intersections.
    for (property_names, expected) in [
        (
            json!({"oneOf": [{"const": "Event1"}, {"const": "Event2"}]}),
            vec!["Event1: ", "Event2: "],
        ),
        (
            json!({"anyOf": [{"const": "Event1"}, {"enum": ["Event2", "Event3"]}]}),
            vec!["Event1: ", "Event2: ", "Event3: "],
        ),
        (
            json!({"allOf": [{"const": "One"}, {"enum": ["One", "Two"]}]}),
            vec!["One: "],
        ),
        (
            json!({"allOf": [{"const": "One"}, {"const": "Two"}]}),
            vec![],
        ),
    ] {
        let fixture = Fixture::new(&json!({"type": "object", "propertyNames": property_names}));
        let mut client = fixture.client("");
        let result = completion(&mut client, &fixture.document_uri, 0, 0);
        let items = result["items"].as_array().unwrap();
        assert_eq!(
            items
                .iter()
                .map(|item| item["insertText"].as_str().unwrap())
                .collect::<Vec<_>>(),
            expected,
            "{property_names}"
        );
        assert!(
            items
                .iter()
                .all(|item| item["kind"] == 10 && item["insertTextFormat"] == 1)
        );
    }
}

#[test]
fn array_item_completion_respects_max_properties() {
    // autoCompletion.test.ts: arrayMaxPropertiesSchema.
    let fixture = Fixture::new(&json!({
        "type": "array",
        "items": {
            "type": "object",
            "maxProperties": 2,
            "properties": {
                "prop1": {"type": "string"},
                "prop2": {"type": "string"},
                "prop3": {"type": "string"}
            }
        }
    }));
    for (yaml, line, col, labels) in [
        ("- ", 0, 2, vec!["prop1", "prop2", "prop3"]),
        ("- prop1:\n  ", 1, 2, vec!["prop2", "prop3"]),
        ("- prop1:\n  p", 1, 3, vec!["prop2", "prop3"]),
        ("- prop1:\n  prop2:\n  ", 2, 2, vec![]),
    ] {
        let mut client = fixture.client(yaml);
        let result = completion(&mut client, &fixture.document_uri, line, col);
        let items = result["items"].as_array().unwrap();
        assert_eq!(
            items
                .iter()
                .map(|item| item["label"].as_str().unwrap())
                .collect::<Vec<_>>(),
            labels
        );
    }
}

#[test]
fn array_property_defaults_use_separate_parent_tab_stops() {
    // autoCompletion.test.ts: parent skeleton array defaults.
    let fixture = Fixture::new(&json!({
        "type": "object",
        "title": "dummy",
        "properties": {
            "bar": {"type": "string", "default": "hello"},
            "num": {"type": "number", "default": "42"},
            "foo-two-default": {"type": "array", "default": ["foo-two-default"], "items": {"type": "string", "default": "item-default"}},
            "foo-default-in-items": {"type": "array", "items": {"type": "string", "default": "foo-default-in-items"}},
            "foo-default-outside": {"type": "array", "default": ["foo-default-outside"], "items": {"type": "string"}}
        },
        "required": ["foo-two-default", "foo-default-in-items", "foo-default-outside", "bar", "num"]
    }));
    let mut client = fixture.client("dummy");
    let result = completion(&mut client, &fixture.document_uri, 0, 3);
    let parent = result["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["label"] == "dummy")
        .unwrap();
    assert_eq!(
        parent["textEdit"]["newText"],
        concat!(
            "bar: hello\nnum: 42\n",
            "foo-two-default:\n  - ${1:foo-two-default}\n",
            "foo-default-in-items:\n  - ${2:foo-default-in-items}\n",
            "foo-default-outside:\n  - ${3:foo-default-outside}",
        )
    );
}

#[test]
fn property_names_resolve_references_inside_an_empty_nested_object() {
    // autoCompletionFix.test.ts: propertyNames keys from definitions $ref.
    let fixture = Fixture::new(&json!({
        "definitions": {"EventName": {"type": "string", "enum": ["None", "Event1", "Event2"]}},
        "type": "object",
        "properties": {"events": {"type": "object", "propertyNames": {"$ref": "#/definitions/EventName"}}},
        "required": ["events"]
    }));
    let mut client = fixture.client("events:\n  ");
    let result = completion(&mut client, &fixture.document_uri, 1, 2);
    assert_eq!(
        result["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["label"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["None", "Event1", "Event2"]
    );
}

#[test]
fn partial_key_on_second_document_uses_that_document() {
    // autoCompletion.test.ts: completion on a scalar in a multi-document file.
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {"timeout": {"type": "number", "default": 60000}}
    }));
    let mut client = fixture.client("---\ntimeout: 10\n...\n---\ntime \n...");
    let result = completion(&mut client, &fixture.document_uri, 4, 3);
    assert_eq!(result["items"][0]["insertText"], "timeout: ${1:60000}");
    assert_eq!(
        result["items"][0]["textEdit"]["range"],
        json!({
            "start": {"line": 4, "character": 0},
            "end": {"line": 4, "character": 4}
        })
    );
}

#[test]
fn plain_text_clients_get_the_first_merged_choice() {
    let fixture = Fixture::new(&json!({
        "allOf": [
            {"properties": {"name": {"type": "string", "default": "first"}}},
            {"properties": {"name": {"type": "string", "default": "second"}}}
        ]
    }));
    let mut client = fixture.client_with_settings(
        "",
        json!({}),
        &Value::Null,
        &Value::Null,
        &json!({"textDocument": {"completion": {"completionItem": {"snippetSupport": false}}}}),
    );
    let result = completion(&mut client, &fixture.document_uri, 0, 0);
    assert_eq!(result["items"].as_array().unwrap().len(), 1);
    let item = &result["items"][0];
    assert_eq!(item["insertTextFormat"], 1);
    assert_eq!(item["insertText"], "name: first");
    assert_eq!(item["textEdit"]["newText"], "name: first");
}

#[test]
fn schema_modeline_does_not_suggest_yaml_properties() {
    let fixture = Fixture::new(&json!({"properties": {"other": {"type": "string"}}}));
    let yaml = format!(
        "# yaml-language-server: $schema={}\nname: test\n",
        fixture.schema_uri
    );
    let mut client = fixture.client(&yaml);
    assert_eq!(
        completion(&mut client, &fixture.document_uri, 0, 0)["items"],
        json!([])
    );
}

#[test]
fn partial_pair_value_inside_root_sequence_keeps_the_original_schema_match() {
    let fixture = Fixture::new(&json!({
        "type": "array",
        "items": {
            "type": "object",
            "properties": {"nested": {
                "anyOf": [
                    {"type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"], "title": "object A"},
                    {"type": "string", "properties": {"other": {"type": "string"}}, "title": "object B"}
                ]
            }}
        }
    }));
    let mut client = fixture.client("- nested:\n    n\n");
    let result = completion(&mut client, &fixture.document_uri, 1, 5);
    assert_eq!(result["items"].as_array().unwrap().len(), 1);
    assert_eq!(result["items"][0]["label"], "other");
    assert_eq!(result["items"][0]["insertText"], "other: ");
}
