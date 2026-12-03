//! `textDocument/definition`, `textDocument/prepareRename`, `textDocument/rename`, and
//! `textDocument/documentLink` (`languageserver/handlers/languageHandlers.js`).

use lsp_server::ErrorCode;
use oxyaml_ide::{definition, links, rename};
use oxyaml_syntax::LineCol;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::cancel::CancelToken;
use crate::ide_bridge::parsed_for_ide;
use crate::ide_bridge::{ide_document, range_json};
use crate::routes::HandlerResult;
use crate::scheduler::error;
use crate::session::Snapshot;
use crate::structure::{DocumentParams, Identifier, Position, invalid};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PositionParams {
    text_document: Identifier,
    position: Position,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RenameParams {
    text_document: Identifier,
    position: Position,
    new_name: String,
}

const fn to_line_col(pos: &Position) -> LineCol {
    LineCol {
        line: pos.line,
        col: pos.character,
    }
}

pub(crate) fn definition(
    snapshot: &Snapshot,
    _token: &CancelToken,
    params: Value,
) -> HandlerResult {
    let params = PositionParams::deserialize(params).map_err(|cause| invalid(&cause))?;
    let uri = params.text_document.uri;
    let Some(document) = snapshot.documents.get(&uri) else {
        return Ok(Value::Null);
    };
    let file = parsed_for_ide(snapshot, document);
    let ide = ide_document(document, snapshot.position_encoding.column_unit());
    let Some(found) = definition::definition(&file, ide, to_line_col(&params.position)) else {
        return Ok(Value::Null);
    };
    let uri_str = uri.as_str();
    Ok(Value::Array(
        found
            .into_iter()
            .map(|link| {
                json!({
                    "targetUri": uri_str,
                    "targetRange": range_json(link.target_range),
                    "targetSelectionRange": range_json(link.target_selection_range),
                })
            })
            .collect(),
    ))
}

pub(crate) fn prepare_rename(
    snapshot: &Snapshot,
    _token: &CancelToken,
    params: Value,
) -> HandlerResult {
    let params = PositionParams::deserialize(params).map_err(|cause| invalid(&cause))?;
    let Some(document) = snapshot.documents.get(&params.text_document.uri) else {
        return Ok(Value::Null);
    };
    let file = parsed_for_ide(snapshot, document);
    let ide = ide_document(document, snapshot.position_encoding.column_unit());
    let Some(range) = rename::prepare_rename(&file, ide, to_line_col(&params.position)) else {
        return Ok(Value::Null);
    };
    Ok(range_json(range))
}

pub(crate) fn rename(snapshot: &Snapshot, _token: &CancelToken, params: Value) -> HandlerResult {
    let params = RenameParams::deserialize(params).map_err(|cause| invalid(&cause))?;
    let uri = params.text_document.uri;
    let Some(document) = snapshot.documents.get(&uri) else {
        return Ok(Value::Null);
    };
    let file = parsed_for_ide(snapshot, document);
    let ide = ide_document(document, snapshot.position_encoding.column_unit());
    match rename::rename(&file, ide, to_line_col(&params.position), &params.new_name) {
        Err(err) => Err(error(ErrorCode::InvalidParams, &err.to_string())),
        Ok(None) => Ok(Value::Null),
        Ok(Some(edits)) => {
            let edits_json: Vec<Value> = edits
                .into_iter()
                .map(|edit| {
                    json!({
                        "range": range_json(edit.range),
                        "newText": edit.new_text,
                    })
                })
                .collect();
            Ok(json!({ "changes": { uri.as_str(): edits_json } }))
        }
    }
}

pub(crate) fn document_link(
    snapshot: &Snapshot,
    _token: &CancelToken,
    params: Value,
) -> HandlerResult {
    let params = DocumentParams::deserialize(params).map_err(|cause| invalid(&cause))?;
    let uri = params.text_document.uri;
    let Some(document) = snapshot.documents.get(&uri) else {
        return Ok(Value::Array(Vec::new()));
    };
    let file = parsed_for_ide(snapshot, document);
    let ide = ide_document(document, snapshot.position_encoding.column_unit());
    let found = links::document_links(&file, ide, uri.as_str());
    Ok(Value::Array(
        found
            .into_iter()
            .map(|link| {
                json!({
                    "target": link.target,
                    "range": range_json(link.range),
                })
            })
            .collect(),
    ))
}
