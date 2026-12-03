//! `textDocument/didOpen`, `didChange` and `didClose` (spec: document-sync).
//!
//! Compared with yls (vscode-languageserver's `TextDocuments`): a change that carries no content
//! changes is ignored, an unknown document is ignored (and logged), and a change whose version is
//! lower than the current one is ignored (yls applies it; docs/DIFFERENCES.md entry 8). An equal
//! version is applied, as in yls.

use gen_lsp_types::{
    DidChangeTextDocumentParams, DidCloseTextDocumentParams, DidOpenTextDocumentParams,
    LspNotificationMethod,
};
use serde::Deserialize;
use serde_json::Value;

use crate::diagnostics;
use crate::documents::Document;
use crate::session::Session;

/// `didOpen`: the sent text replaces any document already open under the uri.
pub(crate) fn did_open(session: &mut Session, params: &Value) {
    let Some(params) =
        parse::<DidOpenTextDocumentParams>(LspNotificationMethod::TextDocumentDidOpen, params)
    else {
        return;
    };
    let item = params.text_document;
    let document = Document::new(item.text, item.version, item.language_id.into());
    if let Some(previous) = session.documents.get(&item.uri) {
        // Work for the replaced text is stale.
        previous.generation_advance();
    }
    let uri = item.uri;
    session.documents.insert(uri.clone(), document);
    session.limit_warnings.cancel(&uri);
    diagnostics::schedule(session, &uri);
}

pub(crate) fn did_change(session: &mut Session, params: &Value) {
    let Some(params) =
        parse::<DidChangeTextDocumentParams>(LspNotificationMethod::TextDocumentDidChange, params)
    else {
        return;
    };
    if params.content_changes.is_empty() {
        return;
    }
    let uri = params.text_document.text_document_identifier.uri;
    let version = params.text_document.version;
    let Some(current) = session.documents.get(&uri) else {
        tracing::warn!(%uri, "didChange for a document that is not open");
        return;
    };
    if version < current.version() {
        return;
    }
    let unit = session.position_encoding.column_unit();
    let updated = current.updated(&params.content_changes, version, unit);
    session.documents.insert(uri.clone(), updated);
    session.limit_warnings.cancel(&uri);
    diagnostics::schedule(session, &uri);
}

pub(crate) fn did_close(session: &mut Session, params: &Value) {
    let Some(params) =
        parse::<DidCloseTextDocumentParams>(LspNotificationMethod::TextDocumentDidClose, params)
    else {
        return;
    };
    session.limit_warnings.cancel(&params.text_document.uri);
    if let Some(document) = session.documents.remove(&params.text_document.uri) {
        document.generation_advance();
    }
    diagnostics::clear(session, &params.text_document.uri);
}

fn parse<'a, T: Deserialize<'a>>(
    method: LspNotificationMethod<'_>,
    params: &'a Value,
) -> Option<T> {
    match T::deserialize(params) {
        Ok(parsed) => Some(parsed),
        Err(error) => {
            tracing::error!(method = method.as_str(), %error, "invalid notification params");
            None
        }
    }
}
