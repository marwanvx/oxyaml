//! Completion context and proposals from yls `services/yamlCompletion.ts`.

mod context;
mod indentation;
mod insert_text;
mod property;
mod value;

use oxyaml_schema::ValidationOptions;
use oxyaml_syntax::{LineCol, ParseOptions, ParsedFile, js_trim, parse_with};
use serde_json::{Value, json};

use crate::cursor::{CursorOptions, DocumentCursor, DocumentSchema, SchemaMatches};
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
    pub detect_indentation: bool,
    pub snippet_support: bool,
    pub markdown_support: bool,
    pub single_quote: bool,
    pub is_kubernetes: bool,
    pub context: CursorOptions<'a>,
}

impl<'a> CompletionOptions<'a> {
    pub(super) fn indentation(&self) -> &'a str {
        self.context.indentation.unwrap_or("  ")
    }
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
    resolve_schema: impl FnOnce(usize) -> Option<DocumentSchema>,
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
        let parse_options =
            ParseOptions::from_settings(options.context.yaml_version, options.context.custom_tags);
        wrapped = parse_with(
            &format!("{{{}}}", text.text()),
            &parse_options,
            Some(text.text()),
        );
        &wrapped
    } else {
        file
    };
    let Some(cursor) = DocumentCursor::locate(document, file, position) else {
        return CompletionList::default();
    };
    let guessed;
    let options = if options.detect_indentation {
        guessed = indentation::guess_indentation(cursor.text, options.indentation());
        CompletionOptions {
            context: CursorOptions {
                indentation: Some(&guessed),
                ..options.context
            },
            ..options
        }
    } else {
        options
    };
    let (context, selection) = CompletionContext::detect(
        cursor.text,
        cursor.yaml_doc,
        position,
        options.indentation().len(),
    );
    let mut collector = Collector::new(&context, options);
    collector.add_custom_tag_value_completions();

    let schema_input = resolve_schema(cursor.doc_index);
    let has_schema = schema_input
        .as_ref()
        .is_some_and(|input| input.usable(cursor.doc_index).is_some());
    let line = cursor.text.line_content(position.line).unwrap_or_default();
    let marker = schema_marker_end(line).filter(|_| {
        is_modeline(line) || oxyaml_syntax::cst::is_in_comment(cursor.text.text(), cursor.offset)
    });
    if !has_schema || marker.is_some() {
        let mut result = CompletionList {
            items: collector.finish(),
        };
        if !has_schema {
            result = inline_schema_completion(document, position, result);
        }
        if marker.is_some_and(|end| {
            cursor.text.line_start(position.line as usize) + end <= cursor.offset
        }) {
            result
                .items
                .extend(registered_schemas().iter().filter_map(schema_url_item));
        }
        return result;
    }
    if let Some(schema_input) = schema_input.as_ref()
        && let Some(prepared) = context.prepare(cursor.yaml_doc, selection)
    {
        collect_schema_completions(&cursor, schema_input, &prepared, options, &mut collector);
    }
    CompletionList {
        items: collector.finish(),
    }
}

fn collect_schema_completions<'a>(
    cursor: &DocumentCursor<'a>,
    schema_input: &DocumentSchema,
    prepared: &self::context::PreparedDocument<'a>,
    options: CompletionOptions<'a>,
    collector: &mut Collector<'a>,
) {
    let ast = prepared.ast(cursor.text.text());
    let sources = prepared.sources();
    let Some(matched) = SchemaMatches::collect(
        schema_input,
        cursor.doc_index,
        &ast,
        None,
        ValidationOptions {
            is_kubernetes: options.is_kubernetes,
            disable_additional_properties: false,
        },
        true,
        options.context.indentation,
    ) else {
        return;
    };
    if let Some(object) = prepared.object() {
        get_property_completions(
            &ast,
            &sources,
            &object,
            &matched,
            collector,
            prepared.ignore_scalars,
        );
    }
    get_value_completions(
        &ast,
        &sources,
        prepared.value_target(cursor.offset),
        &matched,
        cursor.offset,
        prepared.ignore_scalars,
        collector,
    );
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
