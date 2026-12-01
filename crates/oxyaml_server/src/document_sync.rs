//! `textDocument/didOpen`, `didChange` and `didClose` (spec: document-sync).
//!
//! Compared with yls (vscode-languageserver's `TextDocuments`): a change that carries no content
//! changes is ignored, an unknown document is ignored (and logged), and a change whose version is
//! lower than the current one is ignored (yls applies it; docs/DIFFERENCES.md entry 8). An equal
//! version is applied, as in yls.

use gen_lsp_types::{
    DidChangeTextDocumentParams, DidCloseTextDocumentParams, DidOpenTextDocumentParams,
};
use serde::Deserialize;
use serde_json::Value;

use crate::documents::Document;
use crate::log;
use crate::session::Session;

/// `didOpen`: the sent text replaces any document already open under the uri.
pub(crate) fn did_open(session: &mut Session, params: &Value) {
    let Some(params) = parse::<DidOpenTextDocumentParams>("didOpen", params) else {
        return;
    };
    let item = params.text_document;
    let document = Document::new(item.text, item.version);
    if let Some(previous) = session.documents.get(&item.uri) {
        // Work for the replaced text is stale.
        previous.generation_advance();
    }
    session.documents.insert(item.uri, document);
}

pub(crate) fn did_change(session: &mut Session, params: &Value) {
    let Some(params) = parse::<DidChangeTextDocumentParams>("didChange", params) else {
        return;
    };
    if params.content_changes.is_empty() {
        return;
    }
    let uri = params.text_document.text_document_identifier.uri;
    let version = params.text_document.version;
    let Some(current) = session.documents.get(&uri) else {
        log::error(&format!("didChange for a document that is not open: {uri}"));
        return;
    };
    if version < current.version() {
        return;
    }
    let unit = session.position_encoding.column_unit();
    let updated = current.updated(&params.content_changes, version, unit);
    session.documents.insert(uri, updated);
}

pub(crate) fn did_close(session: &mut Session, params: &Value) {
    let Some(params) = parse::<DidCloseTextDocumentParams>("didClose", params) else {
        return;
    };
    if let Some(document) = session.documents.remove(&params.text_document.uri) {
        document.generation_advance();
    }
}

fn parse<'a, T: Deserialize<'a>>(method: &str, params: &'a Value) -> Option<T> {
    match T::deserialize(params) {
        Ok(parsed) => Some(parsed),
        Err(error) => {
            log::error(&format!("invalid {method} params: {error}"));
            None
        }
    }
}
