//! Translation of `/home/marwan/yls-src/test/hover.test.ts` plus anchor and hover-toggle cases.

use std::collections::HashMap;
use std::sync::Arc;

use oxyaml_ide::cursor::{CursorOptions, DocumentSchema};
use oxyaml_ide::doc_text::Document;
use oxyaml_ide::hover::{Hover, HoverOptions, hover};
use oxyaml_schema::{LoadError, ResolveError, SchemaId, SchemaLoader, resolve_schema};
use oxyaml_syntax::{ColumnUnit, LineIndex, ParseOptions, Version, parse_with};
use serde_json::{Value, json};

const SCHEMA_ID: &str = "default_schema_id.yaml";
const SCHEMA_URL: &str = "file:///default_schema_id.yaml";

#[derive(Default)]
struct MemLoader(HashMap<SchemaId, Result<String, LoadError>>);

impl MemLoader {
    fn with(mut self, uri: &str, body: &Value) -> Self {
        self.0.insert(SchemaId::new(uri), Ok(body.to_string()));
        self
    }

    fn with_error(mut self, uri: &str, message: &str) -> Self {
        self.0
            .insert(SchemaId::new(uri), Err(LoadError::new(message)));
        self
    }
}

impl SchemaLoader for MemLoader {
    fn load(&self, id: &SchemaId) -> Result<String, LoadError> {
        self.0
            .get(id)
            .cloned()
            .unwrap_or_else(|| Err(LoadError::new(format!("not found: {}", id.as_str()))))
    }
}

fn caret_position(input: &str) -> (String, usize) {
    let bytes = input.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'|'
            && let Some(ch) = input[i + 1..].chars().next()
        {
            let end = i + 1 + ch.len_utf8();
            if bytes.get(end) == Some(&b'|') {
                let mut content = String::with_capacity(input.len() - 2);
                content.push_str(&input[..i]);
                content.push(ch);
                content.push_str(&input[end + 1..]);
                return (content, i);
            }
        }
    }
    panic!("no |.| caret in test input: {input:?}");
}

fn run_hover_at(
    schema: Option<Value>,
    content: &str,
    offset: usize,
    yaml_version: Version,
    options: HoverOptions<'_>,
) -> Option<Hover> {
    let index = LineIndex::new(content);
    let doc = Document {
        text: content,
        line_index: &index,
        unit: ColumnUnit::Utf16,
    };
    let parse_opts = ParseOptions {
        version: yaml_version,
        custom_tags: Vec::new(),
    };
    let file = parse_with(content, &parse_opts, Some(content));
    let pos = index.line_col(
        content,
        oxyaml_syntax::TextSize::try_from(offset).expect("offset fits"),
        ColumnUnit::Utf16,
    );
    let outcome = schema.map(|body| {
        let loader = MemLoader::default().with(SCHEMA_URL, &body);
        Arc::new(resolve_schema(&loader, &SchemaId::new(SCHEMA_URL)))
    });
    hover(doc, &file, pos, options, |_| {
        outcome.as_ref().map(|o| DocumentSchema {
            outcome: Arc::clone(o),
            url: SCHEMA_URL.to_owned(),
            uri: SCHEMA_ID.to_owned(),
            include_errors_for_sequence: false,
        })
    })
}

fn parse_setup(schema: Value, content_with_caret: &str) -> Hover {
    let (content, offset) = caret_position(content_with_caret);
    run_hover_at(
        Some(schema),
        &content,
        offset,
        Version::V1_2,
        HoverOptions::default(),
    )
    .expect("expected hover result")
}

fn parse_setup_at(schema: Value, content: &str, offset: usize) -> Hover {
    run_hover_at(
        Some(schema),
        content,
        offset,
        Version::V1_2,
        HoverOptions::default(),
    )
    .expect("expected hover result")
}

#[test]
fn hover_on_key_on_root() {
    let schema = json!({
        "type": "object",
        "properties": {
            "cwd": {
                "type": "string",
                "description": "The directory from which bower should run. All relative paths will be calculated according to this setting."
            }
        }
    });
    let hover = parse_setup(schema, "c|w|d: test");
    assert_eq!(
        hover.contents,
        format!(
            "The directory from which bower should run. All relative paths will be calculated according to this setting.\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
}

#[test]
fn hover_on_value_on_root() {
    let schema = json!({
        "type": "object",
        "properties": {
            "cwd": {
                "type": "string",
                "description": "The directory from which bower should run. All relative paths will be calculated according to this setting."
            }
        }
    });
    let hover = parse_setup(schema, "cwd: t|e|st");
    assert_eq!(
        hover.contents,
        format!(
            "The directory from which bower should run. All relative paths will be calculated according to this setting.\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
}

#[test]
fn hover_on_key_with_depth() {
    let schema = json!({
        "type": "object",
        "properties": {
            "scripts": {
                "type": "object",
                "properties": {
                    "postinstall": {
                        "type": "string",
                        "description": "A script to run after install"
                    }
                }
            }
        }
    });
    let hover = parse_setup(schema, "scripts:\n  post|i|nstall: test");
    assert_eq!(
        hover.contents,
        format!("A script to run after install\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})")
    );
}

#[test]
fn hover_on_value_with_depth() {
    let schema = json!({
        "type": "object",
        "properties": {
            "scripts": {
                "type": "object",
                "properties": {
                    "postinstall": {
                        "type": "string",
                        "description": "A script to run after install"
                    }
                }
            }
        }
    });
    let hover = parse_setup(schema, "scripts:\n  postinstall: te|s|t");
    assert_eq!(
        hover.contents,
        format!("A script to run after install\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})")
    );
}

#[test]
fn hover_works_on_both_root_node_and_child_nodes() {
    let schema = json!({
        "type": "object",
        "properties": {
            "scripts": {
                "type": "object",
                "properties": {
                    "postinstall": {
                        "type": "string",
                        "description": "A script to run after install"
                    }
                },
                "description": "Contains custom hooks used to trigger other automated tools"
            }
        }
    });
    let first = parse_setup(schema.clone(), "scr|i|pts:\n  postinstall: test");
    assert_eq!(
        first.contents,
        format!(
            "Contains custom hooks used to trigger other automated tools\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
    let second = parse_setup(schema, "scripts:\n  post|i|nstall: test");
    assert_eq!(
        second.contents,
        format!("A script to run after install\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})")
    );
}

#[test]
fn hover_does_not_show_results_when_there_isnt_description_field() {
    let schema = json!({
        "type": "object",
        "properties": {
            "analytics": { "type": "boolean" }
        }
    });
    let hover = parse_setup(schema, "ana|l|ytics: true");
    assert_eq!(hover.contents, "");
}

#[test]
fn hover_on_first_document_in_multi_document() {
    let schema = json!({
        "type": "object",
        "properties": {
            "analytics": { "type": "boolean" }
        }
    });
    let hover = parse_setup_at(
        schema,
        "---\nanalytics: true\n...\n---\njson: test\n...",
        10,
    );
    assert_eq!(hover.contents, "");
}

#[test]
fn hover_on_second_document_in_multi_document() {
    let schema = json!({
        "type": "object",
        "properties": {
            "analytics": { "type": "boolean" },
            "json": {
                "type": "string",
                "description": "A file path to the configuration file"
            }
        }
    });
    let hover = parse_setup(schema, "---\nanalytics: true\n...\n---\njs|o|n: test\n...");
    assert_eq!(
        hover.contents,
        format!(
            "A file path to the configuration file\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
}

#[test]
fn hover_should_not_return_anything_on_unknown_key_or_value() {
    let schema = json!({ "type": "object", "properties": {} });
    assert_eq!(
        parse_setup(schema.clone(), "m|y|_unknown_hover: test").contents,
        ""
    );
    assert_eq!(parse_setup(schema, "my_unknown_hover: tes|t|").contents, "");
}

#[test]
fn hover_works_on_array_nodes() {
    let schema = json!({
        "type": "object",
        "properties": {
            "authors": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Full name of the author." }
                    }
                }
            }
        }
    });
    let hover = parse_setup(schema, "authors:\n  - n|a|me: Josh");
    assert_eq!(
        hover.contents,
        format!("Full name of the author.\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})")
    );
}

#[test]
fn hover_works_on_additional_array_nodes() {
    let schema = json!({
        "type": "object",
        "properties": {
            "authors": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Full name of the author." },
                        "email": { "type": "string", "description": "Email address of the author." }
                    }
                }
            }
        }
    });
    let hover = parse_setup(schema, "authors:\n  - name: Josh\n  - |e|mail: jp");
    assert_eq!(
        hover.contents,
        format!("Email address of the author.\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})")
    );
}

#[test]
fn hover_works_on_one_of_reference_array_nodes() {
    let schema = json!({
        "type": "object",
        "definitions": {
            "stringoptions": {
                "$id": "#/definitions/stringoptions",
                "type": "array",
                "additionalItems": false,
                "uniqueItems": true,
                "minItems": 1,
                "items": { "oneOf": [{ "type": "string" }] }
            }
        },
        "properties": {
            "ignition": {
                "type": "object",
                "properties": {
                    "proxy": {
                        "type": "object",
                        "properties": {
                            "no_proxy": {
                                "$ref": "#/definitions/stringoptions",
                                "title": "no_proxy (list of strings):",
                                "description": "Specifies a list of strings..."
                            }
                        }
                    }
                }
            },
            "storage": {
                "type": "object",
                "properties": {
                    "raid": {
                        "type": "array",
                        "items": {
                            "oneOf": [{
                                "properties": {
                                    "name": { "type": "string", "title": "name (string):", "description": "The name" },
                                    "devices": {
                                        "$ref": "#/definitions/stringoptions",
                                        "title": "devices (list of strings):",
                                        "description": "The list of devices"
                                    }
                                }
                            }]
                        }
                    }
                }
            }
        }
    });

    let content1 = "ignition:\n  proxy:\n    no_proxy:\n      - 10|.|10.10\n      - service.local\nstorage:\n  raid:\n    - name: Raid\n      devices:\n        - /dev/disk/by-id/ata-WDC_WD10SPZX-80Z10T2_WD-WX41A49H9FT4";
    let res1 = parse_setup(schema.clone(), content1);
    assert_eq!(
        res1.contents,
        format!("#### no\\_proxy (list of strings):\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})")
    );

    let content2 = "ignition:\n  proxy:\n    no_proxy:\n      - 10.10.10.10\n      - service.local\nstorage:\n  raid:\n    - name: Raid\n      devices:\n        - /dev/disk/by-id/ata-WDC_WD|1|0SPZX-80Z10T2_WD-WX41A49H9FT4";
    let res2 = parse_setup(schema, content2);
    assert_eq!(
        res2.contents,
        format!("#### devices (list of strings):\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})")
    );
}

#[test]
fn hover_on_refs_node() {
    let schema = json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "title": { "type": "string", "description": "Title of this file" },
            "refs": { "type": "object" },
            "users": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Name of the user" },
                        "place": { "type": "string", "description": "Place of residence" }
                    }
                }
            }
        }
    });
    let content = "title: meetup\nrefs:\n  place: &default_place NYC\nusers:\n  - name: foo\n    place: SFC\n  - name: bar\n    |p|lace: *default_place";
    let hover = parse_setup(schema, content);
    assert_eq!(
        hover.contents,
        format!("Place of residence\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})")
    );
}

#[test]
fn hover_on_null_property() {
    let schema = json!({
        "type": "object",
        "properties": {
            "childObject": {
                "type": "object",
                "description": "should return this description"
            }
        }
    });
    let hover = parse_setup(schema, "c|h|ildObject: \n");
    assert_eq!(
        hover.contents,
        format!("should return this description\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})")
    );
}

#[test]
fn hover_handles_inline_and_unsupported_patterns() {
    let schema = json!({
        "type": "object",
        "properties": {
            "description": {
                "type": "string",
                "description": "Field with dotall pattern.",
                "pattern": "(?s).*"
            },
            "multilineAndDotall": {
                "type": "string",
                "description": "Field with multiline and dotall pattern.",
                "pattern": "(?ms)^start.*end$"
            },
            "unsupportedPattern": {
                "type": "string",
                "description": "Field with unsupported pattern.",
                "pattern": "(?x)text .*"
            }
        }
    });
    assert_eq!(
        parse_setup(schema.clone(), "description: a|n|y text").contents,
        format!("Field with dotall pattern.\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})")
    );
    assert_eq!(
        parse_setup(
            schema.clone(),
            "multilineAndDotall: start middle c|o|ntent end"
        )
        .contents,
        format!(
            "Field with multiline and dotall pattern.\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
    assert_eq!(
        parse_setup(schema, "unsupportedPattern: text c|o|ntent").contents,
        format!("Field with unsupported pattern.\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})")
    );
}

#[test]
fn hover_on_value_with_multiline_indentation_and_special_string() {
    let schema = json!({
        "type": "object",
        "title": "Person",
        "properties": {
            "firstName": {
                "type": "string",
                "description": "At the top level my_var is shown properly.\n\n    Issue with my_var2\n      here my_var3"
            }
        }
    });
    let (content, offset) = caret_position("fi|r|stName: ");
    let hover = run_hover_at(
        Some(schema),
        &content,
        offset,
        Version::V1_2,
        HoverOptions {
            context: CursorOptions {
                indentation: Some("  "),
                ..CursorOptions::default()
            },
            ..HoverOptions::default()
        },
    )
    .expect("hover");
    assert_eq!(
        hover.contents,
        format!(
            "#### Person\n\nAt the top level my\\_var is shown properly.\n\n&emsp;&emsp;Issue with my\\_var2\n\n&emsp;&emsp;&emsp;here my\\_var3\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
}

#[test]
fn hover_displays_enum_descriptions_and_unique_values() {
    let schema = json!({
        "type": "object",
        "properties": {
            "animal": {
                "type": "string",
                "description": "should return this description",
                "enum": ["cat", "dog", "non"],
                "enumDescriptions": ["", "Canis familiaris"]
            }
        }
    });
    let hover = parse_setup(schema, "animal:\n  ca|t|");
    assert_eq!(
        hover.contents,
        format!(
            "should return this description\n\nAllowed Values:\n\n* `cat`\n* `dog`: Canis familiaris\n* `non`\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );

    let schema_unique = json!({
        "type": "object",
        "properties": {
            "animal": {
                "description": "should return this description",
                "anyOf": [
                    { "enum": ["cat", "dog", "non"], "enumDescriptions": ["", "Canis familiaris"] },
                    { "enum": ["bird", "fish", "non"], "enumDescriptions": ["", "Special fish"] }
                ]
            }
        }
    });
    assert_eq!(
        parse_setup(schema_unique, "animal:\n  no|n|").contents,
        format!(
            "should return this description\n\nAllowed Values:\n\n* `non`\n* `cat`\n* `dog`: Canis familiaris\n* `bird`\n* `fish`: Special fish\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );

    let case1 = json!({
        "type": "object",
        "properties": {
            "animal": {
                "description": "should return this description",
                "anyOf": [
                    { "enum": ["cat", "dog", "fish"], "enumDescriptions": ["1st cat", "1st dog", "1st fish"] },
                    { "enum": ["bird", "fish", "ant"] }
                ]
            }
        }
    });
    assert_eq!(
        parse_setup(case1, "animal:\n  fis|n|").contents,
        format!(
            "should return this description\n\nAllowed Values:\n\n* `ant`\n* `cat`: 1st cat\n* `dog`: 1st dog\n* `fish`: 1st fish\n* `bird`\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );

    let case2 = json!({
        "type": "object",
        "properties": {
            "animal": {
                "description": "should return this description",
                "anyOf": [
                    { "enum": ["cat", "dog", "fish"] },
                    { "enum": ["bird", "fish", "ant"], "enumDescriptions": ["2nd bird", "2nd fish", "2nd ant"] }
                ]
            }
        }
    });
    assert_eq!(
        parse_setup(case2, "animal:\n  fis|n|").contents,
        format!(
            "should return this description\n\nAllowed Values:\n\n* `ant`: 2nd ant\n* `cat`\n* `dog`\n* `fish`: 2nd fish\n* `bird`: 2nd bird\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );

    let case3 = json!({
        "type": "object",
        "properties": {
            "animal": {
                "description": "should return this description",
                "anyOf": [
                    { "enum": ["cat", "dog", "fish"], "enumDescriptions": ["1st cat", "1st dog", "1st fish"] },
                    { "enum": ["bird", "fish", "ant"], "enumDescriptions": ["2nd bird", "2nd fish", "2nd ant"] }
                ]
            }
        }
    });
    assert_eq!(
        parse_setup(case3, "animal:\n  fis|n|").contents,
        format!(
            "should return this description\n\nAllowed Values:\n\n* `ant`: 2nd ant\n* `cat`: 1st cat\n* `dog`: 1st dog\n* `fish`: 1st fish\n* `bird`: 2nd bird\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
}

#[test]
fn hover_displays_escaped_quote_strings_in_enum() {
    let schema = json!({
        "type": "object",
        "properties": {
            "value": {
                "type": "string",
                "description": "Test enum with special quote strings",
                "enum": ["", "\"\"", "''"]
            }
        }
    });
    let hover = parse_setup(schema, "value: |\n|");
    assert_eq!(
        hover.contents,
        format!(
            "Test enum with special quote strings\n\nAllowed Values:\n\n* `\"''\"`\n* `\"\"`\n* `\"\\\"\\\"\"`\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
}

#[test]
fn hover_works_on_examples() {
    let schema = json!({
        "type": "object",
        "properties": {
            "animal": {
                "type": "string",
                "description": "should return this description",
                "enum": ["cat", "dog"],
                "examples": ["cat", { "animal": { "type": "dog" } }]
            }
        }
    });
    let hover = parse_setup(schema, "animal:\n  ca|t|");
    assert_eq!(
        hover.contents,
        format!(
            "should return this description\n\nAllowed Values:\n\n* `cat`\n* `dog`\n\nExample:\n\n```yaml\ncat\n```\n\nExample:\n\n```yaml\nanimal:\n  type: dog\n```\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
}

#[test]
fn hover_uses_final_closest_title_for_a_shared_reference() {
    let schema = json!({
        "type": "object",
        "properties": {
            "first": { "title": "First Parent", "$ref": "#/definitions/shared" },
            "second": { "title": "Second Parent", "$ref": "#/definitions/shared" }
        },
        "definitions": {
            "shared": {
                "type": "object",
                "properties": {
                    "value": { "type": "string", "description": "Shared value" }
                }
            }
        }
    });
    let hover = parse_setup(schema, "first:\n  va|l|ue: a\nsecond:\n  value: b");
    assert_eq!(
        hover.contents,
        format!("#### Second Parent\n\nShared value\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})")
    );
}

#[test]
fn hover_example_prefers_single_quotes_around_a_double_quoted_value() {
    let schema = json!({
        "type": "object",
        "properties": {
            "value": { "type": "string", "examples": ["\"quoted text\""] }
        }
    });
    let hover = parse_setup(schema, "value: qu|o|ted");
    assert_eq!(
        hover.contents,
        format!(
            "Example:\n\n```yaml\n'\"quoted text\"'\n```\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
}

#[test]
fn hover_example_wraps_plain_scalars_at_yaml_line_width() {
    let example = "A string-based path manipulation library. All of the path operations you know and love, with solid support for Windows, POSIX (Linux and Mac OS X), and the web.";
    let schema = json!({
        "type": "object",
        "properties": {
            "value": { "type": "string", "examples": [example] }
        }
    });
    let hover = parse_setup(schema, "value: ex|a|mple");
    assert_eq!(
        hover.contents,
        format!(
            "Example:\n\n```yaml\nA string-based path manipulation library. All of the path operations you know\nand love, with solid support for Windows, POSIX (Linux and Mac OS X), and the\nweb.\n```\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
}

#[test]
fn hover_on_property_next_value_on_null() {
    let schema = json!({
        "type": "object",
        "properties": {
            "childObject": {
                "type": "object",
                "description": "childObject description",
                "properties": {
                    "prop": { "type": "string", "description": "should return this description" }
                }
            }
        }
    });
    let hover = parse_setup(schema, "childObject:\r\n  |p|rop:\r\n  ");
    assert_eq!(
        hover.contents,
        format!("should return this description\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})")
    );
}

#[test]
fn hover_returns_none_on_bad_schema_and_binary_without_schema() {
    let content = "foo:\n bar";
    let index = LineIndex::new(content);
    let doc = Document {
        text: content,
        line_index: &index,
        unit: ColumnUnit::Utf16,
    };
    let file = parse_with(content, &ParseOptions::default(), Some(content));
    let loader = MemLoader::default().with_error("http://google.com", "failed");
    let failed: Arc<Result<oxyaml_schema::ResolvedSchema, ResolveError>> =
        Arc::new(resolve_schema(&loader, &SchemaId::new("http://google.com")));
    let res = hover(
        doc,
        &file,
        oxyaml_syntax::LineCol { line: 0, col: 1 },
        HoverOptions::default(),
        |_| {
            Some(DocumentSchema {
                outcome: Arc::clone(&failed),
                url: "http://google.com".to_owned(),
                uri: "bad-schema.yaml".to_owned(),
                include_errors_for_sequence: false,
            })
        },
    );
    assert!(res.is_none());

    let (bin_content, bin_offset) = caret_position(
        "foo: [ !!binary R0lG|O|DlhDAAMAIQAAP//9/X17unp5WZmZgAAAOfn515eXvPz7Y6OjuDg4J+fn5OTk6enp56enmleECcgggoBADs= ]\n",
    );
    assert!(
        run_hover_at(
            None,
            &bin_content,
            bin_offset,
            Version::V1_2,
            HoverOptions::default()
        )
        .is_none()
    );
}

#[test]
fn hover_preserves_literal_parens_dots_urls_and_markdown_description() {
    let schema = json!({
        "$schema": "http://json-schema.org/draft-07/schema#",
        "type": "object",
        "properties": {
            "parentheses": { "type": "string", "description": "Parentheses should be literal: (abc)(1)." },
            "dotInText": { "type": "string", "description": "Dots should be literal in normal text: v1.2.3, 3.14159, example.com." },
            "repo": { "type": "string", "description": "The YAML Language Server at https://github.com/redhat-developer/yaml-language-server" },
            "repoParens": { "type": "string", "description": "Yaml Language Server (https://github.com/redhat-developer/yaml-language-server)" },
            "bar": {
                "$ref": "#/$defs/veggie",
                "title": "bar title",
                "description": "bar desc",
                "markdownDescription": "bar md desc **bold** \n * line \n* another \n\n"
            }
        },
        "$defs": {
            "veggie": { "type": "string", "enum": ["potato", "carrot"] }
        }
    });
    assert_eq!(
        parse_setup(schema.clone(), "parenth|e|ses: x").contents,
        format!(
            "Parentheses should be literal: (abc)(1).\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
    assert_eq!(
        parse_setup(schema.clone(), "dot|I|nText: x").contents,
        format!(
            "Dots should be literal in normal text: v1.2.3, 3.14159, example.com.\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
    assert_eq!(
        parse_setup(schema.clone(), "rep|o|: x").contents,
        format!(
            "The YAML Language Server at https://github.com/redhat-developer/yaml-language-server\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
    assert_eq!(
        parse_setup(schema.clone(), "repo|P|arens: x").contents,
        format!(
            "Yaml Language Server (https://github.com/redhat-developer/yaml-language-server)\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
    let md_hover = parse_setup(schema, "b|a|r: potato");
    assert!(md_hover.contents.contains("bar md desc **bold**"));
    assert!(md_hover.contents.contains("* another"));
    assert!(!md_hover.contents.contains("bar desc"));
}

#[test]
fn hover_on_any_of() {
    let schema = json!({
        "title": "The Root",
        "description": "Root Object",
        "type": "object",
        "properties": {
            "child": {
                "title": "Child",
                "anyOf": [
                    { "$ref": "#/definitions/FirstChoice" },
                    { "$ref": "#/definitions/SecondChoice" }
                ]
            }
        },
        "required": ["child"],
        "additionalProperties": false,
        "definitions": {
            "FirstChoice": {
                "title": "FirstChoice",
                "description": "The first choice",
                "type": "object",
                "properties": {
                    "choice": { "title": "Choice", "default": "first", "enum": ["first"], "type": "string" },
                    "property_a": { "title": "Property A", "type": "string" }
                },
                "required": ["property_a"]
            },
            "SecondChoice": {
                "title": "SecondChoice",
                "description": "The second choice",
                "type": "object",
                "properties": {
                    "choice": { "title": "Choice", "default": "second", "enum": ["second"], "type": "string" },
                    "property_b": { "title": "Property B", "type": "string" }
                },
                "required": ["property_b"]
            }
        }
    });
    assert_eq!(
        parse_setup(schema.clone(), "ch|i|ld:").contents,
        format!(
            "#### FirstChoice || SecondChoice\n\nThe first choice || The second choice\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
    assert_eq!(
        parse_setup(schema.clone(), "ch|i|ld: \n  property_a: test").contents,
        format!(
            "#### FirstChoice\n\nThe first choice\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
    assert_eq!(
        parse_setup(schema, "ch|i|ld: \n  property_b: test").contents,
        format!(
            "#### SecondChoice\n\nThe second choice\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
}

#[test]
fn hover_on_any_of_parent_description() {
    let zip_schema = json!({
        "title": "The Root",
        "description": "Root Object",
        "type": "object",
        "properties": {
            "optionalZipFile": {
                "title": "ZIP file",
                "anyOf": [{ "type": "string", "pattern": "\\.zip$" }, { "type": "null" }],
                "default": null,
                "description": "Optional ZIP file path."
            }
        },
        "required": ["optionalZipFile"],
        "additionalProperties": false
    });
    assert_eq!(
        parse_setup(zip_schema, "optionalZipF|i|le:").contents,
        format!(
            "#### ZIP file || ZIP file\n\nOptional ZIP file path.\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
}

#[test]
fn hover_on_any_of_concat_descriptions() {
    let concat_schema = json!({
        "title": "The Root",
        "description": "Root Object",
        "type": "object",
        "properties": {
            "child": {
                "title": "Child",
                "anyOf": [
                    { "$ref": "#/definitions/FirstChoice" },
                    { "$ref": "#/definitions/SecondChoice" }
                ],
                "description": "The parent description."
            }
        },
        "required": ["child"],
        "additionalProperties": false,
        "definitions": {
            "FirstChoice": {
                "title": "FirstChoice",
                "description": "The first choice",
                "type": "object",
                "properties": {
                    "property_a": { "type": "string" }
                },
                "required": ["property_a"]
            },
            "SecondChoice": {
                "title": "SecondChoice",
                "description": "The second choice",
                "type": "object",
                "properties": {
                    "property_b": { "type": "string" }
                },
                "required": ["property_b"]
            }
        }
    });
    assert_eq!(
        parse_setup(concat_schema, "ch|i|ld:").contents,
        format!(
            "#### FirstChoice || SecondChoice\n\nThe parent description.\nThe first choice || The second choice\n\nSource: [{SCHEMA_ID}](file:///{SCHEMA_ID})"
        )
    );
}

#[test]
fn hover_yaml_1_1_booleans() {
    let enum_schema = json!({
        "type": "object",
        "properties": {
            "enabled": {
                "type": "boolean",
                "description": "Enable or disable the feature",
                "enum": [true, false]
            }
        }
    });
    for input in ["enabled: |T|rue", "enabled: |F|alse"] {
        let (content, offset) = caret_position(input);
        let h = run_hover_at(
            Some(enum_schema.clone()),
            &content,
            offset,
            Version::V1_1,
            HoverOptions::default(),
        )
        .expect("hover");
        assert!(h.contents.contains("Enable or disable the feature"));
    }

    let const_true = json!({
        "type": "object",
        "properties": {
            "confirmed": { "type": "boolean", "description": "Confirmation flag", "const": true }
        }
    });
    let (c, o) = caret_position("confirmed: |y|es");
    assert!(
        run_hover_at(
            Some(const_true),
            &c,
            o,
            Version::V1_1,
            HoverOptions::default()
        )
        .expect("hover")
        .contents
        .contains("Confirmation flag")
    );

    let const_false = json!({
        "type": "object",
        "properties": {
            "disabled": { "type": "boolean", "description": "Disabled flag", "const": false }
        }
    });
    let (c, o) = caret_position("disabled: |n|o");
    assert!(
        run_hover_at(
            Some(const_false),
            &c,
            o,
            Version::V1_1,
            HoverOptions::default()
        )
        .expect("hover")
        .contents
        .contains("Disabled flag")
    );
}

#[test]
fn hover_schema_source_and_hover_toggle_and_anchor() {
    let schema = json!({
        "type": "object",
        "properties": {
            "cwd": { "type": "string", "description": "The directory from which bower should run." }
        }
    });
    let (content, offset) = caret_position("c|w|d: test");

    let without_source = run_hover_at(
        Some(schema.clone()),
        &content,
        offset,
        Version::V1_2,
        HoverOptions {
            hover_schema_source: false,
            ..HoverOptions::default()
        },
    )
    .expect("hover");
    assert_eq!(
        without_source.contents,
        "The directory from which bower should run."
    );

    let disabled = run_hover_at(
        Some(schema),
        &content,
        offset,
        Version::V1_2,
        HoverOptions {
            hover: false,
            ..HoverOptions::default()
        },
    );
    assert!(disabled.is_none());

    // hoverAnchor: hovering `*defaults` or `item:` with `<<: *defaults`
    let anchor_doc = "defaults: &defaults\n  a: 1\n  b: hello\nitem:\n  <<: *defaults\n  c: true\nref: *defaults";
    let ref_hover = run_hover_at(
        None,
        anchor_doc,
        anchor_doc.find("*defaults").expect("alias") + 1,
        Version::V1_2,
        HoverOptions::default(),
    );
    // In `<<: *defaults`, offset on `*defaults` is inside `<<: *defaults` property -> value is `defaults` object.
    assert_eq!(
        ref_hover.expect("anchor hover").contents,
        "```yaml\na: 1\nb: hello\n\n```"
    );

    let item_hover = run_hover_at(
        None,
        anchor_doc,
        anchor_doc.find("item:").expect("item") + "item:".len(),
        Version::V1_2,
        HoverOptions::default(),
    );
    assert_eq!(
        item_hover.expect("merge hover").contents,
        "```yaml\na: 1\nb: hello\nc: true\n\n```"
    );

    let anchor_off = run_hover_at(
        None,
        anchor_doc,
        anchor_doc.find("item:").expect("item") + "item:".len(),
        Version::V1_2,
        HoverOptions {
            hover_anchor: false,
            ..HoverOptions::default()
        },
    );
    assert!(anchor_off.is_none());
}
