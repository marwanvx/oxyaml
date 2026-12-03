//! Push diagnostics (spec: yaml-syntax-diagnostics). yls validates after every content change and clears on close.
//! Computed on a worker for the version just stored; a result for a version that was edited or closed since is not
//! sent. A new version or a close advances the document's generation, which cancels the work queued or running for
//! the older text. A client that supports `textDocument/diagnostic` pulls instead and gets no push (docs/DIFFERENCES.md
//! entry 2). No artificial delay: yls waits `validationDelayMs` (200 ms) after each change (DIFFERENCES entry 11).

use std::sync::Arc;

use crossbeam_channel::Sender;
use gen_lsp_types::{LspNotificationMethod, LspRequestMethod, Uri};
use lsp_server::{ErrorCode, Message};
use oxyaml_ide::diagnostics::{
    self, Diagnostic, DiagnosticCode, FileSchemas, SchemaInput, StyleOptions,
};
use oxyaml_settings::Settings;
use oxyaml_syntax::{ColumnUnit, ParseOptions, is_js_space};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::cancel::CancelToken;
use crate::documents::Document;
use crate::ide_bridge::{ide_document, range_json, version};
use crate::outgoing::{Purpose, notify};
use crate::routes::HandlerResult;
use crate::scheduler::error;
use crate::schemas::{FileResolution, ResolutionAttempt, SchemaConfiguration, SchemaState};
use crate::session::{InternalEvent, Session, Snapshot};
use oxyaml_resolver::{FetchTask, Workspace};

/// Validates files without an LSP client, sharing the server's schema configuration and cache.
pub struct BatchDiagnostics {
    settings: Settings,
    schemas: SchemaState,
}

impl BatchDiagnostics {
    /// Loads the schema catalog for this settings set before checking files.
    pub fn new(settings: Settings, root: &Uri) -> Self {
        let workspace = Workspace::new(Some(root.as_str()), Vec::new());
        let schemas = SchemaState::for_batch(&settings, &workspace);
        Self { settings, schemas }
    }

    /// Returns the same diagnostics as the server with zero-based UTF-16 positions.
    pub fn check(&self, uri: &Uri, text: String) -> Vec<Diagnostic> {
        compute(
            &Document::new(text, 0, String::new()),
            uri,
            &self.settings,
            &self.schemas,
            ColumnUnit::Utf16,
        )
    }
}

/// How long diagnostics wait for an unanswered settings pull; a client that never answers gets them on the next change.
const SETTINGS_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

fn waiting_for_settings(session: &Session) -> bool {
    session.pulls_in_flight > 0
        && session
            .pull_started
            .is_some_and(|t| t.elapsed() < SETTINGS_WAIT)
}

/// Starts diagnostics for the current text of `uri`.
pub(crate) fn schedule(session: &mut Session, uri: &Uri) {
    if session.client.pull_diagnostics || waiting_for_settings(session) {
        return;
    }
    let Some(document) = session.documents.get(uri).map(Arc::clone) else {
        return;
    };
    let settings = Arc::clone(&session.settings);
    let schemas = Arc::clone(&session.schemas);
    let unit = session.position_encoding.column_unit();
    let sender = session.outgoing.sender();
    let fetch = session.fetch_sender();
    let internal = session.internal_sender();
    let token = document.token();
    let run = document.diagnostics_token();
    let uri = uri.clone();
    if schemas.has_custom_schema_provider()
        && let Some(fetch) = fetch
    {
        let _ = fetch.send(Box::new(move || {
            let cancelled = || token.is_cancelled() || run.is_cancelled();
            if cancelled() {
                return;
            }
            let published = compute(&document, &uri, &settings, &schemas, unit);
            if !cancelled() && document.mark_published() {
                publish(&sender, &uri, &published);
            }
        }));
        return;
    }
    session.spawn(Box::new(move || {
        let cancelled = || token.is_cancelled() || run.is_cancelled();
        if cancelled() {
            return;
        }
        match compute_nonblocking(&document, &uri, &settings, &schemas, unit) {
            ComputeOutcome::Ready(published) => {
                if !cancelled() && document.mark_published() {
                    publish(&sender, &uri, &published);
                }
            }
            ComputeOutcome::Pending {
                configuration,
                tasks,
            } => {
                if cancelled() {
                    return;
                }
                let (Some(fetch), Some(internal)) = (fetch, internal) else {
                    tracing::warn!("fetch pool unavailable; skipping schema fetch");
                    return;
                };
                for task in tasks {
                    let state = Arc::downgrade(&schemas);
                    let configuration = Arc::clone(&configuration);
                    let internal = internal.clone();
                    let _ = fetch.send(Box::new(move || {
                        let waiters = configuration.service.run_fetch(&task);
                        if !waiters.is_empty() {
                            let _ = internal.send(InternalEvent::SchemaLoaded {
                                state,
                                configuration: Arc::downgrade(&configuration),
                                waiters,
                            });
                        }
                    }));
                }
            }
        }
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
        if let Some(document) = session.documents.get(&uri) {
            document.reset_published();
        }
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
    let diagnostics = match snapshot.documents.get(&uri) {
        Some(document) if !token.is_cancelled() => compute(
            document,
            &uri,
            &snapshot.settings,
            &snapshot.schemas,
            snapshot.position_encoding.column_unit(),
        ),
        _ => Vec::new(),
    };
    let items: Vec<_> = diagnostics.iter().map(diagnostic_json).collect();
    Ok(json!({"kind": "full", "items": items}))
}

enum ComputeOutcome {
    Ready(Vec<Diagnostic>),
    Pending {
        configuration: Arc<SchemaConfiguration>,
        tasks: Vec<FetchTask>,
    },
}

fn parse_for_diagnostics(
    document: &Document,
    settings: &Settings,
) -> Option<(ParseOptions, Arc<oxyaml_syntax::ParsedFile>)> {
    // `resolveValidationState`: the `[yaml]` scoped value wins over `yaml.validate`.
    if !settings.validation_enabled() {
        return None;
    }
    let options =
        ParseOptions::from_settings(version(settings.yaml_version), &settings.custom_tags);
    let file = if settings.custom_tags.is_empty() && document.text().chars().all(is_js_space) {
        document.parsed_wrapped(&options)
    } else {
        document.parsed(&options)
    };
    Some((options, file))
}

fn compute_nonblocking(
    document: &Document,
    uri: &Uri,
    settings: &Settings,
    schemas: &SchemaState,
    unit: ColumnUnit,
) -> ComputeOutcome {
    let Some((options, file)) = parse_for_diagnostics(document, settings) else {
        return ComputeOutcome::Ready(Vec::new());
    };
    match schemas.try_resolve(uri, &file, document.id()) {
        ResolutionAttempt::Ready(resolution) => ComputeOutcome::Ready(assemble(
            document,
            uri,
            settings,
            unit,
            &options,
            &file,
            &resolution,
        )),
        ResolutionAttempt::Pending {
            configuration,
            tasks,
        } => ComputeOutcome::Pending {
            configuration,
            tasks,
        },
    }
}

fn compute(
    document: &Document,
    uri: &Uri,
    settings: &Settings,
    schemas: &SchemaState,
    unit: ColumnUnit,
) -> Vec<Diagnostic> {
    let Some((options, file)) = parse_for_diagnostics(document, settings) else {
        return Vec::new();
    };
    let resolution = schemas.resolve(uri, &file);
    assemble(document, uri, settings, unit, &options, &file, &resolution)
}

fn assemble(
    document: &Document,
    uri: &Uri,
    settings: &Settings,
    unit: ColumnUnit,
    options: &ParseOptions,
    file: &oxyaml_syntax::ParsedFile,
    resolution: &FileResolution,
) -> Vec<Diagnostic> {
    let inputs = FileSchemas {
        documents: resolution
            .documents
            .iter()
            .map(|found| {
                found.as_ref().map(|(resolved, is_kubernetes)| SchemaInput {
                    resolved: (*resolved.outcome).as_ref(),
                    url: resolved.uri.as_str(),
                    uri: uri.as_str(),
                    disable_additional_properties: settings.disable_additional_properties,
                    is_kubernetes: *is_kubernetes,
                    include_errors_for_sequence: resolved.include_errors_for_sequence,
                })
            })
            .collect(),
        kubernetes: resolution.kubernetes,
    };
    diagnostics::diagnostics(
        ide_document(document, unit),
        options,
        file,
        &inputs,
        StyleOptions::from_settings(settings),
    )
}

/// Serializes a diagnostic in the exact JSON shape published by `textDocument/publishDiagnostics`.
pub fn diagnostic_json(diagnostic: &Diagnostic) -> Value {
    let code = match diagnostic.code {
        DiagnosticCode::Number(n) => json!(n),
        DiagnosticCode::String(s) => json!(s),
    };
    let mut value = json!({
        "range": range_json(diagnostic.range),
        "message": diagnostic.message,
        "severity": diagnostic.severity as u8,
        "code": code,
        "source": diagnostic.source,
    });
    if !diagnostic.tags.is_empty() {
        value["tags"] = diagnostic.tags.iter().map(|t| *t as u8).collect();
    }
    if let Some(data) = &diagnostic.data {
        value["data"] = data.clone();
    }
    if let Some(related) = &diagnostic.related {
        let origin = json!({"line": 0, "character": 0});
        value["relatedInformation"] = json!([{
            "location": {"uri": related.uri, "range": {"start": origin, "end": origin}},
            "message": related.message,
        }]);
    }
    value
}

/// `connection.sendDiagnostics({ uri, diagnostics })`: no `version`, as yls.
fn publish(sender: &Sender<Message>, uri: &Uri, diagnostics: &[Diagnostic]) {
    let diagnostics: Vec<_> = diagnostics.iter().map(diagnostic_json).collect();
    // A closed channel means the client is gone; the main loop notices on its next read.
    notify(
        sender,
        LspNotificationMethod::TextDocumentPublishDiagnostics.as_str(),
        json!({"uri": uri, "diagnostics": diagnostics}),
    );
}
