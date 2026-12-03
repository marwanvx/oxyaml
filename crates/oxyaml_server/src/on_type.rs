//! `textDocument/onTypeFormatting` from yls's `languageHandlers.ts`.

use gen_lsp_types::{DocumentOnTypeFormattingParams, LspRequestMethod};
use lsp_server::ErrorCode;
use oxyaml_ide::{messages, on_type};
use oxyaml_syntax::LineCol;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::cancel::CancelToken;
use crate::ide_bridge::{ide_document, range_json};
use crate::routes::HandlerResult;
use crate::scheduler::error;
use crate::session::Snapshot;
use crate::structure::invalid;

pub(crate) fn format_on_type(
    snapshot: &Snapshot,
    _token: &CancelToken,
    params: Value,
) -> HandlerResult {
    let params =
        DocumentOnTypeFormattingParams::deserialize(params).map_err(|cause| invalid(&cause))?;
    let Some(document) = snapshot.documents.get(&params.text_document.uri) else {
        return Ok(Value::Null);
    };
    let doc = ide_document(document, snapshot.position_encoding.column_unit());
    let position = LineCol {
        line: params.position.line,
        col: params.position.character,
    };
    // yls only checks yaml.format.enable for whole-document formatting.
    match on_type::format_on_type(doc, position, &params.ch, params.options.tab_size) {
        Ok(Some(edit)) => Ok(json!([{"range": range_json(edit.range), "newText": edit.new_text}])),
        Ok(None) => Ok(Value::Null),
        Err(cause) => Err(error(
            ErrorCode::InternalError,
            &messages::request_failed(
                LspRequestMethod::TextDocumentOnTypeFormatting.as_str(),
                &cause.to_string(),
            ),
        )),
    }
}
