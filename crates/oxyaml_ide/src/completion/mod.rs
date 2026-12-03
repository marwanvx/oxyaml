//! Completion context and key completion, ported from yls `services/yamlCompletion.js`.

mod context;
mod indentation;
mod insert_text;
mod property;

use std::sync::Arc;

use oxyaml_schema::{ResolveError, ResolvedSchema, ValidationOptions, Validator};
use oxyaml_syntax::{LineCol, ParseOptions, ParsedFile, Version, js_trim, parse_with};
use serde_json::Value;

use crate::doc_text::{Document, Text};

use self::context::CompletionContext;
use self::property::get_property_completions;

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

/// `doComplete` (`services/yamlCompletion.js`), currently collecting key/property items; value items are task 3.2.
pub fn complete(
    document: Document<'_>,
    file: &ParsedFile,
    position: LineCol,
    options: CompletionOptions<'_>,
    resolve_schema: impl FnOnce(usize) -> Option<CompletionSchema>,
) -> CompletionList {
    if !options.completion {
        return CompletionList::default();
    }
    let text = Text::new(document);
    let mut result = CompletionList::default();
    let offset = text.offset_at(position);
    if text.text().as_bytes().get(offset.wrapping_sub(1)) == Some(&b':') {
        return result;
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
        return result;
    };
    let Some(schema_input) = resolve_schema(doc_index) else {
        get_value_completions_stub();
        return inline_schema_completion(document, position, result);
    };
    let resolved = schema_input.outcome.as_ref();
    let Ok(resolved) = resolved else {
        get_value_completions_stub();
        return inline_schema_completion(document, position, result);
    };
    let selected = resolved.schema.sequence_item(doc_index);
    if (selected.is_none() || schema_input.include_errors_for_sequence)
        && !resolved.errors.is_empty()
    {
        return inline_schema_completion(document, position, result);
    }
    if let Some(line) = text.line_content(position.line)
        && (line.contains("$schema=") || line.contains("$schema:"))
        && (is_modeline(line) || oxyaml_syntax::cst::is_in_comment(text.text(), offset))
    {
        get_value_completions_stub();
        return result;
    }
    let mut validator = Validator::new(
        &resolved.schema,
        ValidationOptions {
            is_kubernetes: options.is_kubernetes,
            disable_additional_properties: false,
        },
    )
    .with_root_url(&schema_input.url)
    .with_uri(&schema_input.uri)
    .with_sequence_index(doc_index);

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
    if let Some(prepared) = context.prepare(text, yaml_doc, selection)
        && let Some(object) = prepared.object()
    {
        let ast = prepared.ast(text.text());
        let matching_schemas = validator.matching_schemas(&ast, None, None, true);
        result.items = get_property_completions(
            &resolved.schema,
            &ast,
            &prepared.sources(),
            &object,
            &matching_schemas,
            &context,
            options,
        );
    }
    get_value_completions_stub();
    result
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

/// `getValueCompletions` is reserved for task 3.2.
fn get_value_completions_stub() {}
