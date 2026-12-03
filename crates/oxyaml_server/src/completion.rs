//! `textDocument/completion`: blocking schema resolution over the background snapshot.

use gen_lsp_types::Uri;
use lsp_server::ErrorCode;
use oxyaml_ide::completion::{self, CompletionOptions, CompletionSchema};
use oxyaml_syntax::LineCol;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::cancel::CancelToken;
use crate::ide_bridge::{ide_document, parsed_for_ide};
use crate::routes::HandlerResult;
use crate::scheduler::error;
use crate::session::Snapshot;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Identifier {
    uri: Uri,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CompletionParams {
    text_document: Identifier,
    position: Position,
}

#[derive(Deserialize)]
struct Position {
    line: u32,
    character: u32,
}

pub(crate) fn complete(snapshot: &Snapshot, token: &CancelToken, params: Value) -> HandlerResult {
    let params = CompletionParams::deserialize(params)
        .map_err(|cause| error(ErrorCode::InvalidParams, &cause.to_string()))?;
    let uri = params.text_document.uri;
    let Some(document) = snapshot.documents.get(&uri) else {
        return Ok(completion_list_json(Vec::new()));
    };
    if token.is_cancelled() {
        return Err(cancelled_error());
    }
    let settings = &snapshot.settings;
    let file = parsed_for_ide(snapshot, document);
    let ide = ide_document(document, snapshot.position_encoding.column_unit());
    let position = LineCol {
        line: params.position.line,
        col: params.position.character,
    };
    let options = CompletionOptions {
        completion: settings.completion,
        disable_default_properties: settings.disable_default_properties,
        parent_skeleton_selected_first: settings.suggest.parent_skeleton_selected_first,
        indentation: settings.completion_indentation().unwrap_or("  "),
        detect_indentation: settings.detect_completion_indentation,
        snippet_support: snapshot.completion_snippet_support,
        markdown_support: snapshot.completion_markdown_support,
        single_quote: settings.format.single_quote,
        yaml_version: crate::ide_bridge::version(settings.yaml_version),
        custom_tags: &settings.custom_tags,
        is_kubernetes: snapshot.schemas.is_kubernetes_document(uri.as_str()),
    };
    let result = completion::complete(
        ide,
        &file,
        position,
        options,
        |doc_index| {
            let yaml_doc = file.documents.get(doc_index)?;
            let resolved = snapshot.schemas.resolve_document(&uri, yaml_doc)?;
            Some(CompletionSchema {
                outcome: resolved.outcome,
                url: resolved.uri.as_str().to_owned(),
                uri: uri.as_str().to_owned(),
                include_errors_for_sequence: resolved.include_errors_for_sequence,
            })
        },
        || snapshot.schemas.all_registered_schemas(),
    );
    if token.is_cancelled() {
        return Err(cancelled_error());
    }
    Ok(completion_list_json(result.items))
}

fn cancelled_error() -> lsp_server::ResponseError {
    error(ErrorCode::RequestCanceled, "Request cancelled.")
}

fn completion_list_json(items: Vec<Value>) -> Value {
    json!({"isIncomplete": false, "items": Value::Array(items)})
}
