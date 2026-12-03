//! `textDocument/completion`: blocking schema resolution over the background snapshot.

use oxyaml_ide::completion::{self, CompletionOptions};
use oxyaml_syntax::LineCol;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::cancel::CancelToken;
use crate::ide_bridge::{
    TextDocumentPositionParams, cancelled_error, cursor_options, ide_document, parsed_for_ide,
    resolve_document_schema,
};
use crate::routes::HandlerResult;
use crate::session::Snapshot;
use crate::structure::invalid;

pub(crate) fn complete(snapshot: &Snapshot, token: &CancelToken, params: Value) -> HandlerResult {
    let params =
        TextDocumentPositionParams::deserialize(params).map_err(|cause| invalid(&cause))?;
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
        detect_indentation: settings.detect_completion_indentation,
        snippet_support: snapshot.completion_snippet_support,
        markdown_support: snapshot.completion_markdown_support,
        single_quote: settings.format.single_quote,
        is_kubernetes: snapshot.schemas.is_kubernetes_document(uri.as_str()),
        context: cursor_options(settings, settings.completion_indentation()),
    };
    let result = completion::complete(
        ide,
        &file,
        position,
        options,
        |doc_index| resolve_document_schema(snapshot, &uri, &file, doc_index),
        || snapshot.schemas.all_registered_schemas(),
    );
    if token.is_cancelled() {
        return Err(cancelled_error());
    }
    Ok(completion_list_json(result.items))
}

fn completion_list_json(items: Vec<Value>) -> Value {
    json!({"isIncomplete": false, "items": Value::Array(items)})
}
