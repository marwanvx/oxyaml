//! `textDocument/codeLens` and `codeLens/resolve`
//! (`languageserver/handlers/languageHandlers.ts`).

use gen_lsp_types::CodeLens as LspCodeLens;
use oxyaml_ide::commands::command_json;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::cancel::CancelToken;
use crate::ide_bridge::{
    cancelled_error, ide_document, parsed_for_ide, range_json, resolve_document_schema,
};
use crate::routes::HandlerResult;
use crate::session::Snapshot;
use crate::structure::{DocumentParams, invalid};

#[allow(
    clippy::needless_pass_by_value,
    reason = "the signature is fixed by the BackgroundRequest handler type"
)]
pub(crate) fn code_lens(snapshot: &Snapshot, token: &CancelToken, params: Value) -> HandlerResult {
    let params = DocumentParams::deserialize(params).map_err(|cause| invalid(&cause))?;
    let uri = params.text_document.uri;
    let Some(document) = snapshot.documents.get(&uri) else {
        return Ok(Value::Null);
    };
    if token.is_cancelled() {
        return Err(cancelled_error());
    }
    let file = parsed_for_ide(snapshot, document);
    let ide = ide_document(document, snapshot.position_encoding.column_unit());
    let Some(lenses) =
        oxyaml_ide::code_lens::code_lens(&file, ide, &|| token.is_cancelled(), |doc_index| {
            resolve_document_schema(snapshot, &uri, &file, doc_index)
        })
    else {
        return Err(cancelled_error());
    };
    Ok(Value::Array(
        lenses
            .iter()
            .map(|lens| {
                json!({
                    "range": range_json(lens.range),
                    "command": command_json(&lens.command),
                })
            })
            .collect(),
    ))
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "the signature is fixed by the BackgroundRequest handler type"
)]
pub(crate) fn code_lens_resolve(
    _snapshot: &Snapshot,
    _token: &CancelToken,
    params: Value,
) -> HandlerResult {
    LspCodeLens::deserialize(&params).map_err(|cause| invalid(&cause))?;
    Ok(params)
}
