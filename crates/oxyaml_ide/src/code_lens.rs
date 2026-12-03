//! `textDocument/codeLens`: port of `services/yamlCodeLens.ts`, `utils/schemaUrls.ts` (`getSchemaUrls`),
//! and `utils/schemaUtils.ts` (`getSchemaTitle`).

use std::collections::HashSet;

use oxyaml_schema::{Schema, SchemaRef, Val};
use oxyaml_syntax::{LineCol, ParsedFile};

use crate::commands::{Command, VscodeUri, jump_to_schema_command, path_basename};
use crate::cursor::{DocumentSchema, truthy_string};
use crate::doc_text::{Document, Range, Text};
use crate::yaml_scalar::js_value_as_string;

const COMBINED_SCHEMA_PREFIX: &str = "schemaservice://combinedSchema/";

/// One LSP `CodeLens` produced by [`code_lens`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CodeLens {
    pub range: Range,
    pub command: Command,
}

/// `YamlCodeLens.getCodeLens` (`yamlCodeLens.ts`). Returns `None` if `cancelled` turned true.
pub fn code_lens(
    file: &ParsedFile,
    document: Document<'_>,
    cancelled: &dyn Fn() -> bool,
    mut resolve_schema: impl FnMut(usize) -> Option<DocumentSchema>,
) -> Option<Vec<CodeLens>> {
    let text = Text::new(document);
    let mut result = Vec::new();
    for (index, yaml_doc) in file.documents.iter().enumerate() {
        if cancelled() {
            return None;
        }
        let Some(schema_input) = resolve_schema(index) else {
            continue;
        };
        // `yamlCodeLens.ts` wraps the loop in try/catch, stopping on a rejected schema resolution.
        let Ok(resolved) = schema_input.outcome.as_ref() else {
            break;
        };
        let (target_ref, effective_url) = match resolved.schema.sequence_item(index) {
            Some(Val::Obj(selected)) => (
                *selected,
                resolved
                    .schema
                    .node(*selected)
                    .get_str("url")
                    .filter(|url| !url.is_empty()),
            ),
            Some(_) => continue,
            None => match resolved.schema.root() {
                Val::Obj(root) => {
                    let url = (!schema_input.url.is_empty())
                        .then_some(schema_input.url.as_str())
                        .or_else(|| resolved.schema.node(*root).get_str("url"))
                        .filter(|url| !url.is_empty());
                    (*root, url)
                }
                _ => continue,
            },
        };

        let urls = schema_urls(&resolved.schema, target_ref, effective_url);
        let root = yaml_doc.ast.root().map(|id| yaml_doc.ast.node(id));
        let document_offset = root.map_or(usize::from(yaml_doc.range.start), |node| {
            usize::from(node.offset)
        });
        let mut document_position = text.position_at(document_offset);
        if root.is_some_and(|node| u32::from(node.length) == 0) && document_position.col > 0 {
            document_position = LineCol {
                line: document_position.line + 1,
                col: 0,
            };
        }
        let document_range = Range {
            start: document_position,
            end: document_position,
        };

        for (url, sub_schema) in urls {
            let title = schema_title(&resolved.schema, sub_schema, &url);
            result.push(CodeLens {
                range: document_range,
                command: jump_to_schema_command(title, url),
            });
        }
    }
    Some(result)
}

/// `getSchemaUrls` (`utils/schemaUrls.ts`).
fn schema_urls(
    schema: &Schema,
    root: SchemaRef,
    effective_url: Option<&str>,
) -> Vec<(String, SchemaRef)> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    match effective_url {
        Some(url) if !url.is_empty() && !url.starts_with(COMBINED_SCHEMA_PREFIX) => {
            out.push((url.to_owned(), root));
        }
        _ => add_schemas_for_of(schema, root, &mut seen, &mut out),
    }
    out
}

fn add_schemas_for_of(
    schema: &Schema,
    root: SchemaRef,
    seen: &mut HashSet<String>,
    out: &mut Vec<(String, SchemaRef)>,
) {
    let node = schema.node(root);
    for keyword in ["allOf", "anyOf", "oneOf"] {
        if let Some(Val::Arr(items)) = node.get(keyword) {
            add_inner_schema_urls(schema, schema.items(*items), seen, out);
        }
    }
}

fn add_inner_schema_urls(
    schema: &Schema,
    items: &[Val],
    seen: &mut HashSet<String>,
    out: &mut Vec<(String, SchemaRef)>,
) {
    for item in items {
        let Val::Obj(sub) = item else {
            continue;
        };
        if let Some(url) = schema
            .node(*sub)
            .get_str("url")
            .filter(|url| !url.is_empty())
            && seen.insert(url.to_owned())
        {
            out.push((url.to_owned(), *sub));
        }
    }
}

/// `getSchemaTitle` (`utils/schemaUtils.ts`).
#[must_use]
pub fn schema_title(schema: &Schema, r: SchemaRef, url: &str) -> String {
    let uri = VscodeUri::parse(url);
    let fs_path = uri.fs_path();
    let base_name = path_basename(&fs_path);
    if let Some(k8s_version) = kubernetes_version(&uri.path) {
        let fragment_name = uri.fragment.split('/').rfind(|part| !part.is_empty());
        return match fragment_name {
            Some(fragment) => {
                let kind = fragment.rsplit('.').next().unwrap_or(fragment);
                format!("{kind} (Kubernetes {k8s_version})")
            }
            None => format!("Kubernetes {k8s_version}"),
        };
    }

    let node = schema.node(r);
    if let Some(name) = node.get("name") {
        let name = js_value_as_string(schema.arena(), name);
        return format!("{name} ({base_name})");
    }
    if let Some(title) = truthy_string(schema, r, "title") {
        return match truthy_string(schema, r, "description") {
            Some(description) => format!("{title} - {description} ({base_name})"),
            None => format!("{title} ({base_name})"),
        };
    }

    base_name.to_owned()
}

/// Matches `/\/(v\d+\.\d+\.\d+)-standalone-strict\/(?:_definitions|all)\.json$/`.
fn kubernetes_version(path: &str) -> Option<&str> {
    let dir = path
        .strip_suffix("/_definitions.json")
        .or_else(|| path.strip_suffix("/all.json"))?;
    let prefix = dir.strip_suffix("-standalone-strict")?;
    let (_, version) = prefix.rsplit_once('/')?;
    let rest = version.strip_prefix('v')?;
    let mut parts = rest.split('.');
    let valid = parts.next().is_some_and(is_digits)
        && parts.next().is_some_and(is_digits)
        && parts.next().is_some_and(is_digits)
        && parts.next().is_none();
    valid.then_some(version)
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}
