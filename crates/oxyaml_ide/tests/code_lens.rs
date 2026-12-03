//! Translation of `/home/marwan/yls-src/test/yamlCodeLens.test.ts` (except the configuration-pull
//! waiting test, which lives in `crates/oxyaml/tests/code_lens.rs`) plus SchemaStore/command cases.

use std::collections::HashMap;
use std::sync::Arc;

use oxyaml_ide::code_lens::{CodeLens, code_lens};
use oxyaml_ide::commands::{JUMP_TO_SCHEMA, jump_to_schema_command, jump_to_schema_target_uri};
use oxyaml_ide::cursor::DocumentSchema;
use oxyaml_ide::doc_text::{Document, Range};
use oxyaml_schema::{LoadError, SchemaId, SchemaLoader, resolve_schema};
use oxyaml_syntax::{ColumnUnit, LineCol, LineIndex, ParseOptions, parse_with};
use serde_json::{Map, Value, json};

#[derive(Default)]
struct MemLoader {
    schemas: HashMap<SchemaId, Result<String, LoadError>>,
    metadata: HashMap<String, Map<String, Value>>,
}

impl MemLoader {
    fn with(mut self, uri: &str, body: &Value) -> Self {
        self.schemas
            .insert(SchemaId::new(uri), Ok(body.to_string()));
        self
    }

    fn with_metadata(mut self, uri: &str, meta: Map<String, Value>) -> Self {
        self.metadata.insert(uri.to_owned(), meta);
        self
    }
}

impl SchemaLoader for MemLoader {
    fn metadata(&self, uri: &str) -> Option<&Map<String, Value>> {
        self.metadata.get(uri)
    }

    fn load(&self, id: &SchemaId) -> Result<String, LoadError> {
        self.schemas
            .get(id)
            .cloned()
            .unwrap_or_else(|| Err(LoadError::new(format!("not found: {}", id.as_str()))))
    }
}

fn lens(title: &str, uri: &str, line: u32) -> CodeLens {
    let pos = LineCol { line, col: 0 };
    CodeLens {
        range: Range {
            start: pos,
            end: pos,
        },
        command: jump_to_schema_command(title, uri),
    }
}

fn run_with_urls(text: &str, loader: &MemLoader, urls: &[&str]) -> Vec<CodeLens> {
    let index = LineIndex::new(text);
    let doc = Document {
        text,
        line_index: &index,
        unit: ColumnUnit::Utf16,
    };
    let file = parse_with(text, &ParseOptions::default(), Some(text));
    code_lens(&file, doc, &|| false, |doc_index| {
        let url = *urls.get(doc_index).or_else(|| urls.first())?;
        let id = if url.is_empty() {
            SchemaId::new("schemaservice://inline/test.json")
        } else {
            SchemaId::new(url)
        };
        let outcome = Arc::new(resolve_schema(loader, &id));
        Some(DocumentSchema {
            outcome,
            url: url.to_owned(),
            uri: "file:///doc.yaml".to_owned(),
            include_errors_for_sequence: false,
        })
    })
    .expect("not cancelled")
}

#[test]
fn provides_code_lens_with_jump_to_schema_command() {
    let url = "some://url/to/schema.json";
    let loader = MemLoader::default().with(url, &json!({}));
    let result = run_with_urls("foo: bar", &loader, &[url]);
    assert_eq!(result, vec![lens("schema.json", url, 0)]);
}

#[test]
fn places_code_lens_at_beginning_of_file_with_command() {
    let url = "some://url/to/schema.json";
    let loader = MemLoader::default().with(url, &json!({}));
    let result = run_with_urls("foo: bar", &loader, &[url]);
    assert_eq!(
        result[0].range,
        Range {
            start: LineCol { line: 0, col: 0 },
            end: LineCol { line: 0, col: 0 },
        }
    );
    assert_eq!(
        result[0].command,
        jump_to_schema_command("schema.json", url)
    );
    assert_eq!(result[0].command.command, JUMP_TO_SCHEMA);
}

#[test]
fn places_code_lens_at_beginning_of_each_document() {
    let url = "some://url/to/schema.json";
    let loader = MemLoader::default().with(url, &json!({}));
    let result = run_with_urls("foo: bar\n---\nfoo: bar", &loader, &[url]);
    assert_eq!(
        result,
        vec![lens("schema.json", url, 0), lens("schema.json", url, 2)]
    );
}

#[test]
fn places_code_lens_after_separator_for_trailing_empty_document() {
    let url = "some://url/to/schema.json";
    let loader = MemLoader::default().with(url, &json!({}));
    let result = run_with_urls("foo: bar\n---\nfoo: bar\n---\n", &loader, &[url]);
    assert_eq!(result.len(), 3);
    assert_eq!(
        result[2].range,
        Range {
            start: LineCol { line: 4, col: 0 },
            end: LineCol { line: 4, col: 0 },
        }
    );
}

#[test]
fn shows_document_specific_kubernetes_schemas_in_document_order() {
    let pod_url = "https://example.com/v1.36.1-standalone-strict/_definitions.json#/definitions/io.k8s.api.core.v1.Pod";
    let policy_url = "https://example.com/v1.36.1-standalone-strict/_definitions.json#/definitions/io.k8s.api.admissionregistration.v1.MutatingAdmissionPolicy";
    let def_file = "https://example.com/v1.36.1-standalone-strict/_definitions.json";
    let loader = MemLoader::default().with(
        def_file,
        &json!({
            "definitions": {
                "io.k8s.api.core.v1.Pod": {"type": "object"},
                "io.k8s.api.admissionregistration.v1.MutatingAdmissionPolicy": {"type": "object"}
            }
        }),
    );
    let doc = "apiVersion: v1\nkind: Pod\n---\napiVersion: admissionregistration.k8s.io/v1\nkind: MutatingAdmissionPolicy";
    let result = run_with_urls(doc, &loader, &[pod_url, policy_url]);
    assert_eq!(
        result,
        vec![
            lens("Pod (Kubernetes v1.36.1)", pod_url, 0),
            lens(
                "MutatingAdmissionPolicy (Kubernetes v1.36.1)",
                policy_url,
                3
            ),
        ]
    );
}

#[test]
fn shows_kubernetes_version_for_generic_all_json_schema() {
    let url = "https://example.com/v1.36.1-standalone-strict/all.json";
    let loader = MemLoader::default().with(url, &json!({}));
    let result = run_with_urls("apiVersion: v1\nkind: UnknownCoreResource", &loader, &[url]);
    assert_eq!(result, vec![lens("Kubernetes v1.36.1", url, 0)]);
}

#[test]
fn command_title_contains_schema_title() {
    let url = "some://url/to/schema.json";
    let loader = MemLoader::default().with(url, &json!({"title": "fooBar"}));
    let result = run_with_urls("foo: bar", &loader, &[url]);
    assert_eq!(result, vec![lens("fooBar (schema.json)", url, 0)]);
}

#[test]
fn command_title_contains_schema_title_and_description() {
    let url = "some://url/to/schema.json";
    let loader = MemLoader::default().with(
        url,
        &json!({"title": "fooBar", "description": "fooBarDescription"}),
    );
    let result = run_with_urls("foo: bar", &loader, &[url]);
    assert_eq!(
        result,
        vec![lens("fooBar - fooBarDescription (schema.json)", url, 0)]
    );
}

#[test]
fn command_title_uses_schemastore_metadata_name_and_description() {
    let url = "https://example.com/catalog-entry.json";
    let mut meta = Map::new();
    meta.insert("title".to_owned(), json!("Catalog Name"));
    meta.insert("description".to_owned(), json!("Catalog Description"));
    let loader = MemLoader::default()
        .with(url, &json!({"title": "Ignored", "type": "object"}))
        .with_metadata(url, meta);
    let result = run_with_urls("foo: bar", &loader, &[url]);
    assert_eq!(
        result,
        vec![lens(
            "Catalog Name - Catalog Description (catalog-entry.json)",
            url,
            0
        )]
    );
}

#[test]
fn command_title_prefers_own_name_property() {
    let url = "some://url/to/schema.json";
    let loader = MemLoader::default().with(
        url,
        &json!({"name": "ownName", "title": "fooBar", "description": "desc"}),
    );
    let result = run_with_urls("foo: bar", &loader, &[url]);
    assert_eq!(result, vec![lens("ownName (schema.json)", url, 0)]);
}

#[test]
fn does_not_add_file_extension_to_extensionless_schema_uri() {
    let url = "https://json-schema.org/draft/2020-12/schema";
    let loader = MemLoader::default().with(url, &json!({"title": "JSON Schema Draft 2020-12"}));
    let result = run_with_urls("foo: bar", &loader, &[url]);
    assert_eq!(
        result,
        vec![lens("JSON Schema Draft 2020-12 (schema)", url, 0)]
    );
}

#[test]
fn provides_lens_for_one_of_schemas() {
    let loader = MemLoader::default().with(
        "schemaservice://inline/test.json",
        &json!({
            "oneOf": [
                {"url": "some://url/schema1.json"},
                {"url": "some://url/schema2.json"}
            ]
        }),
    );
    let result = run_with_urls("foo: bar", &loader, &[""]);
    assert_eq!(
        result,
        vec![
            lens("schema1.json", "some://url/schema1.json", 0),
            lens("schema2.json", "some://url/schema2.json", 0),
        ]
    );
}

#[test]
fn provides_lens_for_all_of_schemas() {
    let loader = MemLoader::default().with(
        "schemaservice://inline/test.json",
        &json!({
            "allOf": [
                {"url": "some://url/schema1.json"},
                {"url": "some://url/schema2.json"}
            ]
        }),
    );
    let result = run_with_urls("foo: bar", &loader, &[""]);
    assert_eq!(
        result,
        vec![
            lens("schema1.json", "some://url/schema1.json", 0),
            lens("schema2.json", "some://url/schema2.json", 0),
        ]
    );
}

#[test]
fn provides_lens_for_any_of_schemas() {
    let loader = MemLoader::default().with(
        "schemaservice://inline/test.json",
        &json!({
            "anyOf": [
                {"url": "some://url/schema1.json"},
                {"url": "some://url/schema2.json"}
            ]
        }),
    );
    let result = run_with_urls("foo: bar", &loader, &[""]);
    assert_eq!(
        result,
        vec![
            lens("schema1.json", "some://url/schema1.json", 0),
            lens("schema2.json", "some://url/schema2.json", 0),
        ]
    );
}

#[test]
fn combined_schema_with_refs_produces_one_lens_per_schema() {
    let combined = "schemaservice://combinedSchema/file%3A%2F%2F%2Fdoc.yaml";
    let s1 = "some://url/schema1.json";
    let s2 = "some://url/schema2.json";
    let loader = MemLoader::default()
        .with(s1, &json!({"title": "First"}))
        .with(s2, &json!({"title": "Second"}))
        .with(combined, &json!({"allOf": [{"$ref": s1}, {"$ref": s2}]}));
    let result = run_with_urls("foo: bar", &loader, &[combined]);
    assert_eq!(
        result,
        vec![
            lens("First (schema1.json)", s1, 0),
            lens("Second (schema2.json)", s2, 0),
        ]
    );
}

#[test]
fn jump_to_schema_uri_rewriting_matches_yls() {
    assert_eq!(
        jump_to_schema_target_uri(
            "https://example.com/v1.36.1-standalone-strict/_definitions.json#/definitions/io.k8s.api.core.v1.Pod",
            &[],
        ),
        "json-schema://example.com/v1.36.1-standalone-strict/_definitions.json#https%3A%2F%2Fexample.com%2Fv1.36.1-standalone-strict%2F_definitions.json%23%2Fdefinitions%2Fio.k8s.api.core.v1.Pod"
    );
    assert_eq!(
        jump_to_schema_target_uri("https://json-schema.org/draft/2020-12/schema", &[]),
        "json-schema://json-schema.org/draft/2020-12/schema.json#https%3A%2F%2Fjson-schema.org%2Fdraft%2F2020-12%2Fschema"
    );
    assert_eq!(
        jump_to_schema_target_uri("some://url/to/schema.json", &[]),
        "json-schema://url/to/schema.json#some%3A%2F%2Furl%2Fto%2Fschema.json"
    );
    assert_eq!(
        jump_to_schema_target_uri("file:///tmp/schema.json", &[]),
        "file:///tmp/schema.json"
    );
    assert_eq!(
        jump_to_schema_target_uri("schema.json", &["file:///work/"]),
        "file:///work/schema.json"
    );
    assert_eq!(
        jump_to_schema_target_uri(
            "file:///work/schema.json",
            &["vscode-vfs://github/owner/repo"],
        ),
        "vscode-vfs://github/work/schema.json"
    );
    assert_eq!(
        jump_to_schema_target_uri("/tmp/schema.json", &[]),
        "file:///tmp/schema.json"
    );
    let expected_win = if cfg!(windows) {
        "file:///c%3A/work/schema.json"
    } else {
        "file:///c%3A%5Cwork%5Cschema.json"
    };
    assert_eq!(
        jump_to_schema_target_uri(r"C:\work\schema.json", &[]),
        expected_win
    );
}
