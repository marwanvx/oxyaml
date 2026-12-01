//! Push diagnostics (spec: yaml-syntax-diagnostics). yls validates after every content change and clears on close.
//! Computed on a worker for the version just stored; a result for a version that was edited or closed since is not
//! sent. Cancellation of running work, pull diagnostics and `yaml.validate` changes at run time are task 2.3.

use std::sync::Arc;

use crossbeam_channel::Sender;
use gen_lsp_types::{LspNotificationMethod, Uri};
use lsp_server::{Message, Notification};
use oxyaml_ide::diagnostics::{self, Diagnostic};
use oxyaml_settings::{Settings, YamlVersion};
use oxyaml_syntax::{ColumnUnit, ParseOptions, Version};
use serde_json::{Value, json};

use crate::documents::Document;
use crate::session::Session;

/// Starts diagnostics for the current text of `uri`.
pub(crate) fn schedule(session: &mut Session, uri: &Uri) {
    let Some(document) = session.documents.get(uri).map(Arc::clone) else {
        return;
    };
    let settings = Arc::clone(&session.settings);
    let unit = session.position_encoding.column_unit();
    let sender = session.outgoing.sender();
    let token = document.token();
    let uri = uri.clone();
    session.spawn(Box::new(move || {
        if token.is_cancelled() {
            return;
        }
        let published = compute(&document, &settings, unit);
        if token.is_cancelled() {
            return;
        }
        publish(&sender, &uri, &published);
    }));
}

/// `onDidClose`: the diagnostics of a closed document are cleared.
pub(crate) fn clear(session: &Session, uri: &Uri) {
    publish(&session.outgoing.sender(), uri, &[]);
}

fn compute(document: &Document, settings: &Settings, unit: ColumnUnit) -> Vec<Value> {
    // `resolveValidationState` (the `[yaml]` scoped setting) is task 2.3.
    if !settings.validate {
        return Vec::new();
    }
    let version = match settings.yaml_version {
        YamlVersion::V1_1 => Version::V1_1,
        YamlVersion::V1_2 => Version::V1_2,
    };
    let options = ParseOptions::from_settings(version, &settings.custom_tags);
    let diagnostics = diagnostics::diagnostics(
        diagnostics::Document {
            text: document.text(),
            line_index: document.line_index(),
            unit,
        },
        &options,
    );
    diagnostics.iter().map(to_json).collect()
}

fn to_json(diagnostic: &Diagnostic) -> Value {
    let position = |at: oxyaml_syntax::LineCol| json!({"line": at.line, "character": at.col});
    let mut value = json!({
        "range": {"start": position(diagnostic.range.start), "end": position(diagnostic.range.end)},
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
    let notification = Notification::new(
        LspNotificationMethod::TextDocumentPublishDiagnostics
            .as_str()
            .to_owned(),
        json!({"uri": uri, "diagnostics": diagnostics}),
    );
    // A closed channel means the client is gone; the main loop notices on its next read.
    let _ = sender.send(notification.into());
}
