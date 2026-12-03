//! `textDocument/documentSymbol`, `foldingRange` and `selectionRange` (spec: document-structure). Handlers of
//! `languageserver/handlers/languageHandlers.js`: a background task over the snapshot's document; the answer for a
//! document that is not open is null.

use std::sync::Arc;

use gen_lsp_types::{LspRequestMethod, Uri};
use lsp_server::ErrorCode;
use oxyaml_ide::doc_text::Range;
use oxyaml_ide::folding;
use oxyaml_ide::messages;
use oxyaml_ide::selection_ranges;
use oxyaml_ide::symbols::{self, FlatSymbol, HierarchicalSymbol, JsValue};
use oxyaml_syntax::{LineCol, ParseOptions, ParsedFile};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::cancel::CancelToken;
use crate::documents::Document;
use crate::ide_bridge::{ide_document, range_json, version};
use crate::limit_warnings::LimitedFeature;
use crate::routes::HandlerResult;
use crate::scheduler::error;
use crate::session::Snapshot;

/// What yls's handlers answer for a document that is not open.
const NOT_OPEN: Value = Value::Null;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Identifier {
    pub(crate) uri: Uri,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DocumentParams {
    pub(crate) text_document: Identifier,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SelectionParams {
    text_document: Identifier,
    positions: Vec<Position>,
}

#[derive(Deserialize)]
pub(crate) struct Position {
    pub(crate) line: u32,
    pub(crate) character: u32,
}

pub(crate) fn invalid(cause: &serde_json::Error) -> lsp_server::ResponseError {
    error(ErrorCode::InvalidParams, &cause.to_string())
}

/// The tree yls's `yamlDocumentsCache.getYamlDocument(document)` hands to these features: parsed with the options of the
/// last validation unless it used custom tags, which this call's default options replace.
pub(crate) fn parsed(snapshot: &Snapshot, document: &Document) -> Arc<ParsedFile> {
    let settings = &snapshot.settings;
    let options = if settings.custom_tags.is_empty() {
        ParseOptions::from_settings::<String>(version(settings.yaml_version), &[])
    } else {
        ParseOptions::default()
    };
    document.parsed(&options)
}

fn cancelled_error() -> lsp_server::ResponseError {
    error(ErrorCode::RequestCanceled, "Request cancelled.")
}

pub(crate) fn document_symbol(
    snapshot: &Snapshot,
    token: &CancelToken,
    params: Value,
) -> HandlerResult {
    let params = DocumentParams::deserialize(params).map_err(|cause| invalid(&cause))?;
    let uri = params.text_document.uri;
    let Some(document) = snapshot.documents.get(&uri) else {
        return Ok(NOT_OPEN);
    };
    let limit = snapshot.settings.max_items_computed;
    let file = parsed(snapshot, document);
    let ide = ide_document(document, snapshot.position_encoding.column_unit());
    let cancelled = || token.is_cancelled();
    if snapshot.hierarchical_document_symbols {
        let found = symbols::hierarchical_symbols(&file, ide, limit, &cancelled);
        let Some(found) = found else {
            return if token.is_cancelled() {
                Err(cancelled_error())
            } else {
                Ok(Value::Null)
            };
        };
        if found.limit_exceeded {
            snapshot
                .limit_warnings
                .exceeded(&uri, limit, LimitedFeature::DocumentSymbols);
        }
        Ok(Value::Array(
            found.symbols.iter().map(hierarchical).collect(),
        ))
    } else {
        let found = symbols::flat_symbols(&file, ide, limit, &cancelled);
        let Some(found) = found else {
            return if token.is_cancelled() {
                Err(cancelled_error())
            } else {
                Ok(Value::Null)
            };
        };
        if found.limit_exceeded {
            snapshot
                .limit_warnings
                .exceeded(&uri, limit, LimitedFeature::DocumentSymbols);
        }
        let uri = Value::String(uri.as_str().to_owned());
        Ok(Value::Array(
            found.symbols.iter().map(|s| flat(s, &uri)).collect(),
        ))
    }
}

fn hierarchical(symbol: &HierarchicalSymbol) -> Value {
    let mut object = Map::new();
    object.insert("name".to_owned(), json!(symbol.name));
    object.insert("kind".to_owned(), json!(symbol.kind as u8));
    object.insert("range".to_owned(), range_json(symbol.range));
    object.insert(
        "selectionRange".to_owned(),
        range_json(symbol.selection_range),
    );
    object.insert(
        "children".to_owned(),
        Value::Array(symbol.children.iter().map(hierarchical).collect()),
    );
    if let Some(detail) = &symbol.detail {
        object.insert("detail".to_owned(), json!(detail));
    }
    Value::Object(object)
}

fn flat(symbol: &FlatSymbol, uri: &Value) -> Value {
    let mut object = Map::new();
    object.insert("name".to_owned(), json!(symbol.name));
    object.insert("kind".to_owned(), json!(symbol.kind as u8));
    object.insert(
        "location".to_owned(),
        json!({"uri": uri, "range": range_json(symbol.range)}),
    );
    if let Some(container) = js_value(&symbol.container_name) {
        object.insert("containerName".to_owned(), container);
    }
    Value::Object(object)
}

/// `JSON.stringify` of a JS value: `undefined` leaves the property out, a non-finite number is null.
fn js_value(value: &JsValue) -> Option<Value> {
    Some(match value {
        JsValue::Undefined => return None,
        JsValue::Null => Value::Null,
        JsValue::Bool(b) => Value::Bool(*b),
        JsValue::Number(n) => {
            if n.is_finite() && n.fract() == 0.0 && n.abs() < 9.0e15 {
                #[expect(clippy::cast_possible_truncation, reason = "integral and below 2^53")]
                let integer = *n as i64;
                json!(integer)
            } else {
                serde_json::Number::from_f64(*n).map_or(Value::Null, Value::Number)
            }
        }
        JsValue::String(s) => Value::String(s.clone()),
    })
}

pub(crate) fn folding_range(
    snapshot: &Snapshot,
    token: &CancelToken,
    params: Value,
) -> HandlerResult {
    let params = DocumentParams::deserialize(params).map_err(|cause| invalid(&cause))?;
    let uri = params.text_document.uri;
    let Some(document) = snapshot.documents.get(&uri) else {
        return Ok(NOT_OPEN);
    };
    // `maxItemsComputed || capabilities.rangeLimit`: the setting is never 0, so the client's limit never applies.
    let limit = snapshot.settings.max_items_computed;
    let file = parsed(snapshot, document);
    let ide = ide_document(document, snapshot.position_encoding.column_unit());
    let found = folding::folding_ranges(&file, ide, limit, &|| token.is_cancelled());
    match found {
        Err(failure) => Err(error(
            ErrorCode::InternalError,
            &messages::request_failed(
                LspRequestMethod::TextDocumentFoldingRange.as_str(),
                failure.message(),
            ),
        )),
        Ok(None) => Err(cancelled_error()),
        Ok(Some((ranges, exceeded))) => {
            if exceeded {
                snapshot
                    .limit_warnings
                    .exceeded(&uri, limit, LimitedFeature::FoldingRanges);
            }
            Ok(Value::Array(ranges.iter().map(folding_json).collect()))
        }
    }
}

fn folding_json(range: &Range) -> Value {
    json!({
        "startLine": range.start.line,
        "endLine": range.end.line,
        "startCharacter": range.start.col,
        "endCharacter": range.end.col,
    })
}

pub(crate) fn selection_range(
    snapshot: &Snapshot,
    token: &CancelToken,
    params: Value,
) -> HandlerResult {
    let params = SelectionParams::deserialize(params).map_err(|cause| invalid(&cause))?;
    let Some(document) = snapshot.documents.get(&params.text_document.uri) else {
        return Ok(NOT_OPEN);
    };
    let positions: Vec<LineCol> = params
        .positions
        .iter()
        .map(|p| LineCol {
            line: p.line,
            col: p.character,
        })
        .collect();
    let file = parsed(snapshot, document);
    let ide = ide_document(document, snapshot.position_encoding.column_unit());
    let Some(chains) =
        selection_ranges::selection_ranges(&file, ide, &positions, &|| token.is_cancelled())
    else {
        return Err(cancelled_error());
    };
    Ok(Value::Array(chains.iter().map(chain).collect()))
}

/// `SelectionRange`s nest from the innermost out: `{ range, parent }`.
fn chain(ranges: &Vec<Range>) -> Value {
    let mut current: Option<Value> = None;
    for outer_first in ranges {
        let mut object = Map::new();
        object.insert("range".to_owned(), range_json(*outer_first));
        if let Some(parent) = current.take() {
            object.insert("parent".to_owned(), parent);
        }
        current = Some(Value::Object(object));
    }
    current.unwrap_or(Value::Null)
}
