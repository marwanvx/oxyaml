//! Yls completion cases from autoCompletion.test.ts, autoCompletionFix.test.ts, and defaultSnippets.test.ts.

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
fn enum_value_inside_empty_quotes_replaces_both_quotes() {
    // yls#1377: the edit used to keep the closing quote
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {"security": {"type": "string", "enum": ["off", "on"]}}
    }));
    let mut client = fixture.client("security: \"\"\n");
    let result = completion(&mut client, &fixture.document_uri, 0, 11);
    let item = result["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["label"].as_str().unwrap().trim_matches('"') == "on")
        .unwrap();
    assert_eq!(
        item["textEdit"]["range"],
        json!({"start": {"line": 0, "character": 10}, "end": {"line": 0, "character": 12}})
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

#[test]
fn value_completions_include_defaults_enums_and_builtin_types() {
    let fixture = Fixture::new(&json!({
        "properties": {
            "flag": {"type": ["boolean", "null"], "default": false},
            "choice": {
                "type": "string",
                "enum": ["@value", "name: value", "name:value", "42"],
                "enumDescriptions": ["At sign", "Mapping", "Plain colon", "Numeric string"]
            }
        }
    }));
    let mut client = fixture.client("flag: \nchoice: ");
    let result = completion(&mut client, &fixture.document_uri, 0, 6);
    let items = result["items"].as_array().expect("completion items");
    assert_eq!(
        items
            .iter()
            .map(|item| item["label"].as_str())
            .collect::<Vec<_>>(),
        [Some("false"), Some("true"), Some("null")]
    );
    assert_eq!(items[0]["detail"], "Default value");

    let result = completion(&mut client, &fixture.document_uri, 1, 8);
    let items = result["items"].as_array().expect("completion items");
    assert_eq!(
        items
            .iter()
            .map(|item| item["insertText"].as_str())
            .collect::<Vec<_>>(),
        [
            Some("\"@value\""),
            Some("\"name: value\""),
            Some("name:value"),
            Some("\"42\"")
        ]
    );
    assert_eq!(items[3]["documentation"], "Numeric string");
}

#[test]
fn const_completion_replaces_partial_value_and_trailing_spaces() {
    let fixture = Fixture::new(&json!({"properties": {"name": {"const": "my name"}}}));
    let mut client = fixture.client("name: my    \n");
    let result = completion(&mut client, &fixture.document_uri, 0, 8);
    assert_eq!(
        result["items"],
        json!([{
            "kind": 12,
            "label": "my name",
            "insertText": "my name",
            "insertTextFormat": 2,
            "textEdit": {
                "newText": "my name",
                "range": {
                    "start": {"line": 0, "character": 6},
                    "end": {"line": 0, "character": 13}
                }
            }
        }])
    );
}

/// yls lowercases Windows file paths in the schema URLs it offers.
fn shown_uri(uri: &str) -> String {
    if cfg!(windows) {
        uri.to_lowercase()
    } else {
        uri.to_owned()
    }
}

#[test]
fn schema_modeline_completion_can_use_registered_urls_without_a_resolved_schema() {
    let fixture = Fixture::new(&json!({"type": "object"}));
    let line = "# yaml-language-server: $schema=";
    let mut client = fixture.client(line);
    let result = completion(
        &mut client,
        &fixture.document_uri,
        0,
        u32::try_from(line.len()).unwrap(),
    );
    assert_eq!(
        result["items"],
        json!([{
            "kind": 21,
            "label": shown_uri(&fixture.schema_uri),
            "insertText": shown_uri(&fixture.schema_uri),
            "insertTextFormat": 1,
            "insertTextMode": 1
        }])
    );
}

fn items_at(fixture: &Fixture, content: &str, line: u32, col: u32) -> Vec<Value> {
    let mut capabilities = common::editor_capabilities();
    capabilities["textDocument"]["completion"]["completionItem"]["documentationFormat"] =
        json!(["markdown", "plaintext"]);
    let mut client = fixture.client_with_settings(
        content,
        json!({}),
        &Value::Null,
        &Value::Null,
        &capabilities,
    );
    completion(&mut client, &fixture.document_uri, line, col)["items"]
        .as_array()
        .expect("completion items")
        .clone()
}

#[test]
fn value_completions_offer_defaults_and_examples_in_order() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {"foodItems": {"type": "string", "examples": ["Apple", "Banana"], "default": "Carrot"}}
    }));
    let items = items_at(&fixture, "foodItems: ", 0, 11);
    assert_eq!(
        items
            .iter()
            .map(|item| item["insertText"].as_str())
            .collect::<Vec<_>>(),
        [Some("Carrot"), Some("Apple"), Some("Banana")]
    );
    assert_eq!(items[0]["detail"], "Default value");
    assert!(items[1].get("detail").is_none());
}

#[test]
fn array_enum_completion_replaces_the_item_and_preserves_dash_spacing() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {"references": {"type": "array", "items": {"enum": ["Test"]}}}
    }));
    for (yaml, cursor, start, text) in [
        ("references:\n  -", 3, 3, " Test"),
        ("references:\n  - ", 4, 4, "Test"),
        ("references:\n  - T", 5, 4, "Test"),
    ] {
        let items = items_at(&fixture, yaml, 1, cursor);
        assert_eq!(
            items,
            [json!({
                "kind": 12, "label": "Test", "insertText": text, "insertTextFormat": 2,
                "textEdit": {
                    "newText": text,
                    "range": {
                        "start": {"line": 1, "character": start},
                        "end": {"line": 1, "character": cursor}
                    }
                }
            })],
            "{yaml:?}"
        );
    }
}

#[test]
fn array_value_completion_keeps_const_documentation_and_enum_type() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {
            "test": {"type": "array", "items": {"anyOf": [
                {"const": "value1", "description": "desc1"},
                {"const": "value2", "description": "desc2"}
            ]}},
            "version": {"type": "array", "items": {
                "enum": ["12.1", 13, "13.1", "14.0", "all", 14.4, false, null, ["test"]],
                "type": ["string", "integer", "number", "boolean", "object", "array"]
            }}
        }
    }));
    let items = items_at(&fixture, "test:\n  - ", 1, 4);
    assert_eq!(
        items
            .iter()
            .map(|item| (&item["insertText"], &item["documentation"]))
            .collect::<Vec<_>>(),
        [
            (&json!("value1"), &json!("desc1")),
            (&json!("value2"), &json!("desc2"))
        ]
    );
    let items = items_at(&fixture, "version:\n  - ", 1, 4);
    assert_eq!(
        items
            .iter()
            .map(|item| item["insertText"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "\"12.1\"",
            "13",
            "\"13.1\"",
            "\"14.0\"",
            "all",
            "14.4",
            "false",
            "null",
            "\n  - ${1:test}\n"
        ]
    );
}

#[test]
fn empty_array_property_suggests_an_object_item() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {
            "authors": {"type": "array", "items": {"type": "object", "properties": {
                "name": {"type": "string"},
                "email": {"type": "string"}
            }}}
        }
    }));
    let items = items_at(&fixture, "authors:\n", 1, 0);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["label"], "- (array item) object");
    assert_eq!(items[0]["kind"], 9);
    assert_eq!(items[0]["insertText"], "- ");
    assert_eq!(
        items[0]["documentation"],
        json!({"kind": "markdown", "value": "Create an item of an array type `object`\n ```\n- \n```"})
    );
}

#[test]
fn additional_properties_offer_const_and_snippet_values_from_subschemas() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "additionalProperties": {"anyOf": [
            {"type": "string", "const": "test1"},
            {"type": "string", "defaultSnippets": [{"label": "snippet", "body": "snippetBody"}]}
        ]}
    }));
    let items = items_at(&fixture, "value: \n", 0, 7);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["insertText"], "test1");
    assert_eq!(items[1]["insertText"], "snippetBody");
    assert_eq!(items[1]["sortText"], "snippet");
}

#[test]
fn standalone_array_snippet_preserves_indent_and_excludes_existing_keys() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {
            "array": {"type": "array", "defaultSnippets": [{
                "label": "My array item", "body": {"item1": "$1", "item2": "$2"}
            }], "items": {"item1": {"type": "string"}, "item2": {"type": "string"}}}
        }
    }));
    for (yaml, line, col, expected) in [
        ("array:\n  - ", 1, 4, "item1: $1\n  item2: $2"),
        ("array:\n  ", 1, 2, "- item1: $1\n  item2: $2"),
        ("array:  ", 0, 7, "\n  - item1: $1\n    item2: $2"),
        (
            "array:\n  - item1: asd\n    item2: asd\n  ",
            3,
            2,
            "- item1: $1\n  item2: $2",
        ),
        ("array:\n  - item1: asd\n    ", 2, 4, "item2: $2"),
    ] {
        let items = items_at(&fixture, yaml, line, col);
        assert_eq!(items.len(), 1, "{yaml:?}: {items:?}");
        assert_eq!(items[0]["label"], "My array item", "{yaml:?}");
        assert_eq!(items[0]["insertText"], expected, "{yaml:?}");
    }
    assert_eq!(
        items_at(
            &fixture,
            "array:\n  - item1: asd\n    item2: asd\n    ",
            3,
            4
        ),
        Vec::<Value>::new()
    );
}

#[test]
fn snippet_quoting_and_metadata_match_the_value_position() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {
            "string": {"type": "string", "defaultSnippets": [{
                "label": "My string item", "bodyText": "test $1"
            }]},
            "boolean": {"type": "boolean", "defaultSnippets": [{
                "label": "My boolean item", "bodyText": "false"
            }]},
            "snippet": {"type": "object", "defaultSnippets": [{
                "label": "Object body", "body": {"string": "true", "raw": "^true", "boolean": false},
                "suggestionKind": 15, "sortText": "custom", "markdownDescription": "**Example**"
            }]}
        }
    }));
    let items = items_at(&fixture, "string:  ", 0, 8);
    assert_eq!(items[0]["insertText"], "test ");
    assert_eq!(items[0]["filterText"], "test $1");
    let items = items_at(&fixture, "boolean: tr\n", 0, 9);
    assert_eq!(items[0]["insertText"], "false");
    assert_eq!(items[0]["textEdit"]["range"]["start"]["character"], 9);
    assert_eq!(items[0]["textEdit"]["range"]["end"]["character"], 11);
    let items = items_at(&fixture, "snippet: ", 0, 9);
    assert_eq!(
        items[0]["insertText"],
        "\n  string: \"true\"\n  raw: true\n  boolean: false"
    );
    assert_eq!(items[0]["kind"], 15);
    assert_eq!(items[0]["sortText"], "custom");
    assert_eq!(
        items[0]["documentation"],
        json!({"kind": "markdown", "value": "**Example**"})
    );
}

#[test]
fn nested_arrays_in_structured_snippets_keep_indentation() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {
            "arrayArraySnippet": {
                "type": "object",
                "defaultSnippets": [{
                    "label": "Array Array Snippet",
                    "body": {"apple": [[{"name": "source", "resource": "$3"}]]}
                }]
            }
        }
    }));
    let expected = "apple:\n    - - name: source\n        resource: $3";
    let items = items_at(&fixture, "arrayArrayS  ", 0, 11);
    assert_eq!(
        items[0]["insertText"],
        format!("arrayArraySnippet:\n  {expected}")
    );
    let items = items_at(&fixture, "arrayArraySnippet: ", 0, 19);
    assert_eq!(items[0]["insertText"], format!("\n  {expected}"));
    let items = items_at(&fixture, "arrayArraySnippet:\n  ", 1, 2);
    assert_eq!(
        items[0]["insertText"],
        "apple:\n  - - name: source\n      resource: $3"
    );
}

#[test]
fn configured_custom_tags_are_available_alongside_value_items() {
    let fixture = Fixture::new(&json!({"properties": {"key": {"const": "value"}}}));
    let mut client = fixture.client_with_settings(
        "key: ",
        json!({"customTags": ["!Scalar", "!Sequence sequence", "!Invalid unknown"]}),
        &Value::Null,
        &Value::Null,
        &common::editor_capabilities(),
    );
    let result = completion(&mut client, &fixture.document_uri, 0, 5);
    assert_eq!(
        result["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["insertText"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["!Scalar ", "!Sequence ", "value"]
    );
}

#[test]
fn regular_expression_completion_keeps_items_before_malformed_documentation() {
    let fixture = Fixture::new(&json!({
        "properties": {"render": {
            "type": "string", "enum": ["Markdown", "Regular expression", "Text"],
            "enumDescriptions": ["Markdown", "Pattern", "Plain text"]
        }}
    }));
    let items = items_at(&fixture, "render: Markdown", 0, 14);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["label"], "Markdown");
}

#[test]
fn regular_expression_completion_uses_the_pattern_from_markdown_documentation() {
    let fixture = Fixture::new(&json!({
        "properties": {"render": {
            "type": "string", "enum": ["Regular expression"],
            "markdownEnumDescriptions": ["Pattern: \"n\""]
        }}
    }));
    let items = items_at(&fixture, "render: ", 0, 8);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["label"], "\"\\n\"");
    assert_eq!(items[0]["insertText"], "\"\\n\"");
    assert_eq!(items[0]["textEdit"]["newText"], "\"\\n\"");
}

#[test]
fn tuple_values_in_flow_arrays_use_the_item_at_the_cursor() {
    let fixture = Fixture::new(&json!({
        "properties": {"tuple": {"type": "array", "items": [
            {"const": "first"}, {"const": "second"}
        ]}}
    }));
    let items = items_at(&fixture, "tuple: [first, false]", 0, 18);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["insertText"], "second");
}

#[test]
fn item_defaults_and_examples_wrap_into_array_value_proposals() {
    let fixture = Fixture::new(&json!({
        "properties": {"array": {"type": "array", "items": {
            "type": "array", "items": {"type": "string", "default": "test", "examples": ["example"]}
        }}}
    }));
    let items = items_at(&fixture, "array: ", 0, 7);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["label"], "Default value");
    assert_eq!(items[0]["insertText"], "\n  - ${1:test}\n");
    assert_eq!(items[1]["label"], "[[\"example\"]]");
    assert_eq!(items[1]["insertText"], "\n  - ${1:example}\n");
}

#[test]
fn null_string_and_null_enum_values_remain_distinct_at_a_false_value() {
    let fixture = Fixture::new(&json!({
        "properties": {"value": {"type": ["string", "null", "boolean"], "enum": ["null", null, false]}}
    }));
    let items = items_at(&fixture, "value: false", 0, 12);
    assert_eq!(
        items
            .iter()
            .map(|item| item["insertText"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["\"null\"", "null", "false"]
    );
}

#[test]
fn array_const_completion_preserves_block_scalar_and_blank_line_behavior() {
    let fixture = Fixture::new(&json!({
        "type": "object",
        "properties": {"test": {"type": "array", "items": {
            "type": "object", "properties": {"constProp": {"type": "string", "const": "const1", "description": "test desc"}}
        }}}
    }));
    for (yaml, col) in [
        ("test:\n  - constProp:\n    ", 4),
        ("test:\n  - constProp:\n  ", 2),
    ] {
        assert!(items_at(&fixture, yaml, 2, col).is_empty(), "{yaml:?}");
    }
    let items = items_at(&fixture, "test:\n  - constProp: |-\n      ", 2, 6);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["insertText"], "const1");
    assert_eq!(items[0]["documentation"], "test desc");
    let items = items_at(&fixture, "test:\n  - constProp: |-\n  ", 2, 2);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["label"], "- (array item) object");
    assert_eq!(items[0]["insertText"], "- ");
}

#[test]
fn registered_schema_urls_are_available_in_mid_file_modelines() {
    let fixture = Fixture::new(&json!({"properties": {"foo": {"type": "string"}}}));
    for marker in ["# yaml-language-server: $schema=", "# $schema: "] {
        let mut client = fixture.client(&format!("foo:\n  bar\n{marker}"));
        let result = completion(
            &mut client,
            &fixture.document_uri,
            2,
            u32::try_from(marker.len()).unwrap(),
        );
        assert_eq!(result["items"][0]["label"], shown_uri(&fixture.schema_uri));
        assert_eq!(result["items"][0]["kind"], 21);
    }
}

#[test]
fn root_const_is_available_when_the_cursor_cannot_select_a_yaml_node() {
    let fixture = Fixture::new(&json!({"const": "root"}));
    let items = items_at(&fixture, "# comment\nkey: value", 0, 3);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["label"], "root");
    assert_eq!(items[0]["insertText"], "root");
}

#[test]
fn invalid_nested_snippet_preserves_proposals_already_collected() {
    let fixture = Fixture::new(&json!({
        "properties": {"x": {
            "const": "first",
            "defaultSnippets": [
                {"body": {"array": [null]}},
                {"label": "later", "body": "later"}
            ]
        }}
    }));
    let items = items_at(&fixture, "x: ", 0, 3);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["insertText"], "first");
}
