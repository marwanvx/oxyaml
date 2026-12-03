//! `textDocument/hover` (`languageserver/handlers/languageHandlers.js` `hoverHandler`).

use gen_lsp_types::Uri;
use lsp_server::ErrorCode;
use oxyaml_ide::hover::{self, HoverOptions, HoverSchema};
use oxyaml_syntax::LineCol;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::cancel::CancelToken;
use crate::ide_bridge::{ide_document, parsed_for_ide, range_json};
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
struct HoverParams {
    text_document: Identifier,
    position: Position,
}

#[derive(Deserialize)]
struct Position {
    line: u32,
    character: u32,
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "the signature is fixed by the BackgroundRequest handler type"
)]
pub(crate) fn hover(snapshot: &Snapshot, token: &CancelToken, params: Value) -> HandlerResult {
    let params = HoverParams::deserialize(params)
        .map_err(|cause| error(ErrorCode::InvalidParams, &cause.to_string()))?;
    let uri = params.text_document.uri;
    let Some(document) = snapshot.documents.get(&uri) else {
        return Ok(Value::Null);
    };
    if !snapshot.settings.hover {
        return Ok(Value::Null);
    }
    if token.is_cancelled() {
        return Err(error(ErrorCode::RequestCanceled, "Request cancelled."));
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
        indentation: settings.indentation.as_deref(),
        disable_additional_properties: settings.disable_additional_properties,
    };
    let result = hover::hover(ide, &file, position, options, |doc_index| {
        let yaml_doc = file.documents.get(doc_index)?;
        let resolved = snapshot.schemas.resolve_document(&uri, yaml_doc)?;
        Some(HoverSchema {
            outcome: resolved.outcome,
            url: resolved.uri.as_str().to_owned(),
            uri: uri.as_str().to_owned(),
            include_errors_for_sequence: resolved.include_errors_for_sequence,
        })
    });
    if token.is_cancelled() {
        return Err(error(ErrorCode::RequestCanceled, "Request cancelled."));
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
