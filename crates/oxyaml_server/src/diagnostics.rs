//! Push diagnostics (spec: yaml-syntax-diagnostics). yls validates after every content change and clears on close.
//! Computed on a worker for the version just stored; a result for a version that was edited or closed since is not
//! sent. A new version or a close advances the document's generation, which cancels the work queued or running for
//! the older text. A client that supports `textDocument/diagnostic` pulls instead and gets no push (docs/DIFFERENCES.md
//! entry 2). No artificial delay: yls waits `validationDelayMs` (200 ms) after each change (DIFFERENCES entry 11).

use std::sync::{Arc, Weak};

use gen_lsp_types::{LspNotificationMethod, LspRequestMethod, Uri};
use lsp_server::{ErrorCode, Notification};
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
use crate::outgoing::Purpose;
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

/// Starts diagnostics for the current text of `uri`.
pub(crate) fn schedule(session: &mut Session, uri: &Uri) {
    if session.client.pull_diagnostics || session.waiting_for_settings() {
        return;
    }
    let Some(document) = session.documents.get(uri).map(Arc::clone) else {
        return;
    };
    let settings = Arc::clone(&session.settings);
    let schemas = Arc::clone(&session.schemas);
    let unit = session.position_encoding.column_unit();
    let Some(internal) = session.internal_sender() else {
        return;
    };
    let token = document.token();
    let run = document.diagnostics_token();
    let uri = uri.clone();
    let blocking = schemas.has_custom_schema_provider();
    let job = Box::new(move || {
        if token.is_cancelled() || run.is_cancelled() {
            return;
        }
        let outcome = if blocking {
            ComputeOutcome::Ready(compute(&document, &uri, &settings, &schemas, unit))
        } else {
            compute_nonblocking(&document, &uri, &settings, &schemas, unit)
        };
        let event = match outcome {
            ComputeOutcome::Ready(diagnostics) => DiagnosticEvent::Ready {
                notification: publish_notification(&uri, &diagnostics),
                uri,
                document_id: document.id(),
                run,
            },
            ComputeOutcome::Pending {
                configuration,
                tasks,
            } => DiagnosticEvent::Pending {
                state: Arc::downgrade(&schemas),
                configuration,
                tasks,
            },
        };
        let _ = internal.send(InternalEvent::Diagnostics(event));
    });
    if blocking {
        session.spawn_fetch(job);
    } else {
        session.spawn(job);
    }
}

pub(crate) enum DiagnosticEvent {
    Ready {
        uri: Uri,
        document_id: u64,
        run: CancelToken,
        notification: Notification,
    },
    Pending {
        state: Weak<SchemaState>,
        configuration: Arc<SchemaConfiguration>,
        tasks: Vec<FetchTask>,
    },
}

impl DiagnosticEvent {
    pub(crate) fn apply(self, session: &Session) {
        match self {
            Self::Ready {
                uri,
                document_id,
                run,
                notification,
            } => {
                if session.documents.get(&uri).is_some_and(|document| {
                    document.id() == document_id && !run.is_cancelled() && document.mark_published()
                }) {
                    let _ = session.outgoing.sender().send(notification.into());
                }
            }
            Self::Pending {
                state,
                configuration,
                tasks,
            } => {
                let Some(internal) = session.internal_sender() else {
                    return;
                };
                // Every reservation needs a fetch, even when the document closed or changed.
                for task in tasks {
                    let state = state.clone();
                    let configuration = Arc::clone(&configuration);
                    let internal = internal.clone();
                    session.spawn_fetch(Box::new(move || {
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
    }
}

/// `onDidClose` (yls `languageserver/handlers/validationHandlers.ts`) clears the closed document's diagnostics.
pub(crate) fn clear(session: &Session, uri: &Uri) {
    if session.client.pull_diagnostics {
        return;
    }
    let _ = session
        .outgoing
        .sender()
        .send(publish_notification(uri, &[]).into());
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

/// `connection.sendDiagnostics` (yls `languageserver/handlers/validationHandlers.ts`) omits the version.
fn publish_notification(uri: &Uri, diagnostics: &[Diagnostic]) -> Notification {
    let diagnostics: Vec<_> = diagnostics.iter().map(diagnostic_json).collect();
    Notification {
        method: LspNotificationMethod::TextDocumentPublishDiagnostics
            .as_str()
            .to_owned(),
        params: json!({"uri": uri, "diagnostics": diagnostics}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capabilities::PositionEncoding;
    use crate::document_sync;
    use crate::session::{BackgroundJob, ClientSupport};
    use crossbeam_channel::{Receiver, unbounded};
    use lsp_server::Message;

    const URI: &str = "file:///work/test.yaml";

    fn session() -> (
        Session,
        Receiver<Message>,
        Receiver<BackgroundJob>,
        Receiver<InternalEvent>,
    ) {
        let (sender, messages) = unbounded();
        let (fetch, fetches) = unbounded();
        let (internal, events) = unbounded();
        let mut session = Session::new(
            PositionEncoding::Utf16,
            ClientSupport::from_capabilities(&gen_lsp_types::ClientCapabilities::default()),
            sender,
        );
        session.arm_workers(fetch, internal);
        (session, messages, fetches, events)
    }

    fn open(session: &mut Session, text: &str) {
        document_sync::did_open(
            session,
            &json!({
                "textDocument": {"uri": URI, "languageId": "yaml", "version": 1, "text": text}
            }),
        );
    }

    fn close(session: &mut Session) {
        document_sync::did_close(session, &json!({"textDocument": {"uri": URI}}));
    }

    fn compute_diagnostics(
        session: &mut Session,
        events: &Receiver<InternalEvent>,
    ) -> DiagnosticEvent {
        session.take_jobs().pop().expect("diagnostics worker job")();
        let InternalEvent::Diagnostics(event) = events.try_recv().expect("diagnostics event")
        else {
            panic!("expected a diagnostics event");
        };
        event
    }

    fn published(messages: &Receiver<Message>) -> Value {
        let Message::Notification(message) = messages.try_recv().expect("published diagnostics")
        else {
            panic!("expected a diagnostics notification");
        };
        assert_eq!(
            message.method,
            LspNotificationMethod::TextDocumentPublishDiagnostics.as_str()
        );
        message.params["diagnostics"].clone()
    }

    #[test]
    fn serialized_results_cannot_publish_after_close_or_replacement() {
        let (mut session, messages, _, events) = session();
        open(&mut session, "a: [\n");
        let closed_result = compute_diagnostics(&mut session, &events);
        close(&mut session);
        assert_eq!(published(&messages), json!([]));
        closed_result.apply(&session);
        assert!(messages.is_empty());

        open(&mut session, "a: [\n");
        let replaced_result = compute_diagnostics(&mut session, &events);
        document_sync::did_change(
            &mut session,
            &json!({
                "textDocument": {"uri": URI, "version": 2},
                "contentChanges": [{"text": "a: 1\n"}]
            }),
        );
        compute_diagnostics(&mut session, &events).apply(&session);
        assert_eq!(published(&messages), json!([]));
        replaced_result.apply(&session);
        assert!(messages.is_empty());
    }

    #[test]
    fn closing_a_document_does_not_drop_its_reserved_fetch() {
        let (mut session, messages, fetches, events) = session();
        let schema = "https://example.test/inline.json";
        session.client_associations = Arc::new(json!([[{
            "uri": schema, "schema": {"properties": {"a": {"type": "string"}}}
        }]]));
        session.refresh_schemas(false);
        let text = format!("# yaml-language-server: $schema={schema}\na: 1\n");
        open(&mut session, &text);
        let pending = compute_diagnostics(&mut session, &events);
        close(&mut session);
        assert_eq!(published(&messages), json!([]));
        pending.apply(&session);
        fetches
            .try_recv()
            .expect("reserved fetch survives cancellation")();
        assert!(matches!(
            events.try_recv(),
            Ok(InternalEvent::SchemaLoaded { .. })
        ));

        open(&mut session, &text);
        compute_diagnostics(&mut session, &events).apply(&session);
        assert_eq!(
            published(&messages)[0]["message"],
            "Incorrect type. Expected \"string\"."
        );
    }
}
