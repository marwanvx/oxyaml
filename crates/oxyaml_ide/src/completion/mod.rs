//! Completion context and key completion, ported from yls `services/yamlCompletion.js`.

mod context;
mod insert_text;
mod property;

use std::sync::Arc;

use oxyaml_schema::{ResolveError, ResolvedSchema, ValidationOptions, Validator};
use oxyaml_syntax::{LineCol, ParseOptions, ParsedFile, Version, parse_with};
use serde_json::Value;

use crate::doc_text::{Document, Text};

use self::context::{
    CompletionContext, find_object_for_blank_position, find_object_for_existing_property,
    find_synthetic_object,
};
use self::property::get_property_completions;

/// Settings and client capabilities used by `yamlCompletion.doComplete`.
#[derive(Clone, Copy, Debug)]
pub struct CompletionOptions<'a> {
    pub completion: bool,
    pub disable_default_properties: bool,
    pub parent_skeleton_selected_first: bool,
    pub indentation: &'a str,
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
    let Some((doc_index, yaml_doc)) = match_offset_to_document(text.offset_at(position), file)
    else {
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

    let Some(context) = CompletionContext::detect(document, file, position, options.indentation)
    else {
        return result;
    };
    if context.skip || context.current_key_is_falsey || !context.is_key_position {
        get_value_completions_stub();
        return result;
    }
    if context.current_property_key.is_some() {
        let Some(target) =
            find_object_for_existing_property(&yaml_doc.ast, text.offset_at(position))
        else {
            return result;
        };
        let matching_schemas = validator.matching_schemas(&yaml_doc.ast, None, None, true);
        result.items = get_property_completions(
            &resolved.schema,
            &yaml_doc.ast,
            target,
            &matching_schemas,
            &context,
            options,
        );
        return result;
    }
    if context.line_content.trim().is_empty()
        && let Some(target) = yaml_doc.ast.root()
        && matches!(
            yaml_doc.ast.node(target).kind,
            oxyaml_syntax::AstKind::Object { .. }
        )
    {
        let matching_schemas = validator.matching_schemas(&yaml_doc.ast, None, None, true);
        result.items = get_property_completions(
            &resolved.schema,
            &yaml_doc.ast,
            target,
            &matching_schemas,
            &context,
            options,
        );
        return result;
    }
    if context.line_content.is_empty()
        && yaml_doc.ast.root().is_some_and(|target| {
            matches!(
                yaml_doc.ast.node(target).kind,
                oxyaml_syntax::AstKind::Array { .. }
            )
        })
    {
        return result;
    }
    if context.line_content.trim().is_empty()
        && let Some(target) =
            find_object_for_blank_position(&yaml_doc.ast, text.offset_at(position))
    {
        let matching_schemas = validator.matching_schemas(&yaml_doc.ast, None, None, true);
        result.items = get_property_completions(
            &resolved.schema,
            &yaml_doc.ast,
            target,
            &matching_schemas,
            &context,
            options,
        );
        return result;
    }
    let Some(patched_text) = context.patched_text.as_deref() else {
        get_value_completions_stub();
        return result;
    };
    let parse_options = ParseOptions::from_settings(options.yaml_version, options.custom_tags);
    let patched_file = parse_with(patched_text, &parse_options, Some(patched_text));
    let Some(patched_doc) = patched_file.documents.get(context.doc_index) else {
        return result;
    };
    let Some(synthetic_key) = context.synthetic_key.as_deref() else {
        return result;
    };
    let Some(target) = find_synthetic_object(&patched_doc.ast, synthetic_key) else {
        return result;
    };
    let matching_schemas = validator.matching_schemas(&patched_doc.ast, None, None, true);
    result.items = get_property_completions(
        &resolved.schema,
        &patched_doc.ast,
        target,
        &matching_schemas,
        &context,
        options,
    );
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
    let rest = after_hash.trim_start_matches(char::is_whitespace);
    if rest.len() == after_hash.len() {
        return false;
    }
    if let Some(after_prefix) = rest.strip_prefix("yaml-language-server") {
        return after_prefix
            .trim_start_matches(char::is_whitespace)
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
