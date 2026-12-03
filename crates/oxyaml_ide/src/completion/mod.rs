//! Completion context and proposals from yls `services/yamlCompletion.ts`.

mod context;
mod indentation;
mod insert_text;
mod property;
mod value;

use std::sync::Arc;

use oxyaml_schema::{ResolveError, ResolvedSchema, ValidationOptions, Validator};
use oxyaml_syntax::{LineCol, ParseOptions, ParsedFile, Version, js_trim, parse_with};
use serde_json::{Value, json};

use crate::doc_text::{Document, Text};

use self::context::CompletionContext;
use self::property::{Collector, get_property_completions};
use self::value::get_value_completions;

/// Settings and client capabilities used by `yamlCompletion.doComplete`.
#[derive(Clone, Copy, Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent settings and client capabilities"
)]
pub struct CompletionOptions<'a> {
    pub completion: bool,
    pub disable_default_properties: bool,
    pub parent_skeleton_selected_first: bool,
    pub indentation: &'a str,
    pub detect_indentation: bool,
    pub snippet_support: bool,
    pub markdown_support: bool,
    pub single_quote: bool,
    pub yaml_version: Version,
    pub custom_tags: &'a [String],
    pub is_kubernetes: bool,
}

/// The schema association for the YAML document containing the completion position.
pub struct CompletionSchema {
    pub outcome: Arc<Result<ResolvedSchema, ResolveError>>,
    pub url: String,
    pub uri: String,
    pub include_errors_for_sequence: bool,
}

/// LSP completion items returned by one request.
#[derive(Default, Debug)]
pub struct CompletionList {
    pub items: Vec<Value>,
}

/// `YamlCompletion.doComplete` at the negotiated LSP position.
pub fn complete(
    document: Document<'_>,
    file: &ParsedFile,
    position: LineCol,
    options: CompletionOptions<'_>,
    resolve_schema: impl FnOnce(usize) -> Option<CompletionSchema>,
    registered_schemas: impl FnOnce() -> Vec<Value>,
) -> CompletionList {
    if !options.completion {
        return CompletionList::default();
    }
    let text = Text::new(document);
    let offset = text.offset_at(position);
    if text.text().as_bytes().get(offset.wrapping_sub(1)) == Some(&b':') {
        return CompletionList::default();
    }
    let wrapped;
    let file = if js_trim(text.text()).is_empty() {
        let options = ParseOptions::from_settings(options.yaml_version, options.custom_tags);
        wrapped = parse_with(&format!("{{{}}}", text.text()), &options, Some(text.text()));
        &wrapped
    } else {
        file
    };
    let Some((doc_index, yaml_doc)) = match_offset_to_document(offset, file) else {
        return CompletionList::default();
    };
    let guessed;
    let options = if options.detect_indentation {
        guessed = indentation::guess_indentation(text, options.indentation);
        CompletionOptions {
            indentation: &guessed,
            ..options
        }
    } else {
        options
    };
    let (context, selection) =
        CompletionContext::detect(text, yaml_doc, position, options.indentation.len());
    let mut collector = Collector::new(&context, options);
    collector.add_custom_tag_value_completions();

    let schema_input = resolve_schema(doc_index);
    let resolved = schema_input.as_ref().and_then(|input| {
        let resolved = input.outcome.as_ref().as_ref().ok()?;
        let selected = resolved.schema.sequence_item(doc_index);
        (resolved.errors.is_empty() || (selected.is_some() && !input.include_errors_for_sequence))
            .then_some((input, resolved, selected))
    });
    let line = text.line_content(position.line).unwrap_or_default();
    let marker = schema_marker_end(line)
        .filter(|_| is_modeline(line) || oxyaml_syntax::cst::is_in_comment(text.text(), offset));
    if resolved.is_none() || marker.is_some() {
        let mut result = CompletionList {
            items: collector.finish(),
        };
        if resolved.is_none() {
            result = inline_schema_completion(document, position, result);
        }
        if marker.is_some_and(|end| text.line_start(position.line as usize) + end <= offset) {
            result
                .items
                .extend(registered_schemas().iter().filter_map(schema_url_item));
        }
        return result;
    }
    if let Some((schema_input, resolved, selected)) = resolved
        && let Some(prepared) = context.prepare(text, yaml_doc, selection)
    {
        let ast = prepared.ast(text.text());
        let schema = &resolved.schema;
        let sources = prepared.sources();
        let matching_schemas = Validator::new(
            schema,
            ValidationOptions {
                is_kubernetes: options.is_kubernetes,
                disable_additional_properties: false,
            },
        )
        .with_root_url(&schema_input.url)
        .with_uri(&schema_input.uri)
        .with_sequence_index(doc_index)
        .matching_schemas(&ast, None, None, true);
        if let Some(object) = prepared.object() {
            get_property_completions(
                schema,
                &ast,
                &sources,
                &object,
                &matching_schemas,
                &mut collector,
                prepared.ignore_scalars,
            );
        }
        get_value_completions(
            schema,
            selected.unwrap_or_else(|| schema.root()),
            &ast,
            &sources,
            prepared.value_target(offset),
            &matching_schemas,
            offset,
            prepared.ignore_scalars,
            &mut collector,
        );
    }
    CompletionList {
        items: collector.finish(),
    }
}

fn schema_marker_end(line: &str) -> Option<usize> {
    line.match_indices("$schema").find_map(|(start, marker)| {
        let end = start + marker.len();
        matches!(line.as_bytes().get(end), Some(b'=' | b':')).then_some(end + 1)
    })
}

fn schema_url_item(schema: &Value) -> Option<Value> {
    let uri = schema["uri"].as_str()?;
    let mut item = json!({
        "kind": 21,
        "label": schema["name"].as_str().unwrap_or(uri),
        "insertText": uri,
        "insertTextFormat": 1,
        "insertTextMode": 1,
    });
    if let Some(detail) = schema["description"].as_str() {
        item["detail"] = json!(detail);
    }
    Some(item)
}

fn inline_schema_completion(
    document: Document<'_>,
    position: LineCol,
    mut result: CompletionList,
) -> CompletionList {
    let text = Text::new(document);
    if position.line == 0
        && position.col == 0
        && text.line_content(0).is_some_and(|line| !is_modeline(line))
    {
        result.items.push(serde_json::json!({
            "kind": 1,
            "label": "Inline schema",
            "insertText": "# yaml-language-server: $schema=",
            "insertTextFormat": 1
        }));
    }
    result
}

fn is_modeline(line: &str) -> bool {
    let Some(after_hash) = line.strip_prefix('#') else {
        return false;
    };
    let rest = after_hash.trim_start_matches(oxyaml_syntax::is_js_space);
    if rest.len() == after_hash.len() {
        return false;
    }
    if let Some(after_prefix) = rest.strip_prefix("yaml-language-server") {
        return after_prefix
            .trim_start_matches(oxyaml_syntax::is_js_space)
            .starts_with(':');
    }
    rest.starts_with("$schema:")
}

fn match_offset_to_document(
    offset: usize,
    file: &ParsedFile,
) -> Option<(usize, &oxyaml_syntax::YamlDocument)> {
    for (index, document) in file.documents.iter().enumerate() {
        if usize::from(document.range.start) <= offset && offset <= usize::from(document.range.end)
        {
            return Some((index, document));
        }
    }
    (file.documents.len() == 1).then(|| (0, &file.documents[0]))
}
