//! `textDocument/hover` (`languageserver/handlers/languageHandlers.js` `hoverHandler`).

use oxyaml_ide::hover::{self, HoverOptions};
use oxyaml_syntax::LineCol;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::cancel::CancelToken;
use crate::ide_bridge::{
    TextDocumentPositionParams, cancelled_error, cursor_options, ide_document, parsed_for_ide,
    range_json, resolve_document_schema,
};
use crate::routes::HandlerResult;
use crate::session::Snapshot;
use crate::structure::invalid;

#[allow(
    clippy::needless_pass_by_value,
    reason = "the signature is fixed by the BackgroundRequest handler type"
)]
pub(crate) fn hover(snapshot: &Snapshot, token: &CancelToken, params: Value) -> HandlerResult {
    let params =
        TextDocumentPositionParams::deserialize(params).map_err(|cause| invalid(&cause))?;
    let uri = params.text_document.uri;
    let Some(document) = snapshot.documents.get(&uri) else {
        return Ok(Value::Null);
    };
    if !snapshot.settings.hover {
        return Ok(Value::Null);
    }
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
    let options = HoverOptions {
        hover: settings.hover,
        hover_anchor: settings.hover_anchor,
        hover_schema_source: settings.hover_schema_source,
        disable_additional_properties: settings.disable_additional_properties,
        context: cursor_options(settings, settings.indentation.as_deref()),
    };
    let result = hover::hover(ide, &file, position, options, |doc_index| {
        resolve_document_schema(snapshot, &uri, &file, doc_index)
    });
    if token.is_cancelled() {
        return Err(cancelled_error());
    }
    match result {
        Some(found) => Ok(json!({
            "contents": {
                "kind": "markdown",
                "value": found.contents,
            },
            "range": range_json(found.range),
        })),
        None => Ok(Value::Null),
    }
}
