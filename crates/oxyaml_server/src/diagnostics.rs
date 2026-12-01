//! Push diagnostics (spec: yaml-syntax-diagnostics). yls validates after every content change and clears on close.
//! Computed on a worker for the version just stored; a result for a version that was edited or closed since is not
//! sent. A new version or a close advances the document's generation, which cancels the work queued or running for
//! the older text. A client that supports `textDocument/diagnostic` pulls instead and gets no push (docs/DIFFERENCES.md
//! entry 2). No artificial delay: yls waits `validationDelayMs` (200 ms) after each change (DIFFERENCES entry 11).

use std::sync::Arc;

use crossbeam_channel::Sender;
use gen_lsp_types::{LspNotificationMethod, LspRequestMethod, Uri};
use lsp_server::{ErrorCode, Message};
use oxyaml_ide::diagnostics::{self, Diagnostic};
use oxyaml_settings::Settings;
use oxyaml_syntax::{ColumnUnit, ParseOptions};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::cancel::CancelToken;
use crate::documents::Document;
use crate::ide_bridge::{ide_document, range_json, version};
use crate::outgoing::{Purpose, notify};
use crate::routes::HandlerResult;
use crate::scheduler::error;
use crate::session::{Session, Snapshot};

/// Starts diagnostics for the current text of `uri`.
pub(crate) fn schedule(session: &mut Session, uri: &Uri) {
    if session.client.pull_diagnostics {
        return;
    }
    let Some(document) = session.documents.get(uri).map(Arc::clone) else {
        return;
    };
    let settings = Arc::clone(&session.settings);
    let unit = session.position_encoding.column_unit();
    let sender = session.outgoing.sender();
    let token = document.token();
    let run = document.diagnostics_token();
    let uri = uri.clone();
    session.spawn(Box::new(move || {
        let cancelled = || token.is_cancelled() || run.is_cancelled();
        if cancelled() {
            return;
        }
        let published = compute(&document, &settings, unit);
        if cancelled() {
            return;
        }
        publish(&sender, &uri, &published);
    }));
}

/// `onDidClose`: the diagnostics of a closed document are cleared.
pub(crate) fn clear(session: &Session, uri: &Uri) {
    if session.client.pull_diagnostics {
        return;
    }
    publish(&session.outgoing.sender(), uri, &[]);
}

/// The settings changed: yls revalidates every open document. A pull client is told to ask again.
pub(crate) fn revalidate_all(session: &mut Session) {
    if session.client.pull_diagnostics {
        if session.client.diagnostic_refresh {
            session.outgoing.send(
                Purpose::Refresh,
                LspRequestMethod::WorkspaceDiagnosticRefresh,
                (),
            );
        }
        return;
    }
    for uri in session.documents.uris() {
        schedule(session, &uri);
    }
}

/// `textDocument/diagnostic`: a full report for the open document, empty for an unknown one.
#[allow(
    clippy::needless_pass_by_value,
    reason = "the signature is fixed by the BackgroundRequest handler type"
)]
pub(crate) fn pull(snapshot: &Snapshot, token: &CancelToken, params: Value) -> HandlerResult {
    let uri = Uri::deserialize(&params["textDocument"]["uri"])
        .map_err(|cause| error(ErrorCode::InvalidParams, &cause.to_string()))?;
    let items = match snapshot.documents.get(&uri) {
        Some(document) if !token.is_cancelled() => compute(
            document,
            &snapshot.settings,
            snapshot.position_encoding.column_unit(),
        ),
        _ => Vec::new(),
    };
    Ok(json!({"kind": "full", "items": items}))
}

fn compute(document: &Document, settings: &Settings, unit: ColumnUnit) -> Vec<Value> {
    // `resolveValidationState`: the `[yaml]` scoped value wins over `yaml.validate`.
    if !settings.validation_enabled() {
        return Vec::new();
    }
    let options =
        ParseOptions::from_settings(version(settings.yaml_version), &settings.custom_tags);
    let diagnostics = diagnostics::diagnostics(
        ide_document(document, unit),
        &options,
        &document.parsed(&options),
    );
    diagnostics.iter().map(to_json).collect()
}

fn to_json(diagnostic: &Diagnostic) -> Value {
    let mut value = json!({
        "range": range_json(diagnostic.range),
        "message": diagnostic.message,
        "severity": diagnostic.severity as u8,
        "code": diagnostic.code,
        "source": diagnostic.source,
    });
    if !diagnostic.tags.is_empty() {
        value["tags"] = diagnostic.tags.iter().map(|t| *t as u8).collect();
    }
    value
}

/// `connection.sendDiagnostics({ uri, diagnostics })`: no `version`, as yls.
fn publish(sender: &Sender<Message>, uri: &Uri, diagnostics: &[Value]) {
    // A closed channel means the client is gone; the main loop notices on its next read.
    notify(
        sender,
        LspNotificationMethod::TextDocumentPublishDiagnostics.as_str(),
        json!({"uri": uri, "diagnostics": diagnostics}),
    );
}
