//! Session state: owned by the main loop, read by background tasks through a [`Snapshot`].

use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use gen_lsp_types::{ClientCapabilities, LspRequestMethod, MarkupKind};
use lsp_server::{Message, Request};
use oxyaml_resolver::{Waiter, Workspace};
use oxyaml_settings::Settings;
use serde_json::Value;

use crate::cancel::CancelToken;
use crate::capabilities::{PositionEncoding, formatting_registers};
use crate::diagnostics::DiagnosticEvent;
use crate::documents::Documents;
use crate::formatting::FormatterRegistration;
use crate::limit_warnings::LimitWarnings;
use crate::outgoing::{ClientContent, Outgoing, Purpose};
use crate::routes::BackgroundRequest;
use crate::schemas::{SchemaConfiguration, SchemaSettingsSnapshot, SchemaState};

/// Work a local handler hands to the scheduler's pool once it returns.
pub(crate) type BackgroundJob = Box<dyn FnOnce() + Send + 'static>;

/// Notifications sent from workers back to the main loop.
pub(crate) enum InternalEvent {
    Diagnostics(DiagnosticEvent),
    CatalogLoaded {
        state: Weak<SchemaState>,
    },
    SchemaLoaded {
        state: Weak<SchemaState>,
        configuration: Weak<SchemaConfiguration>,
        waiters: Vec<Waiter>,
    },
}

/// Maximum initial wait for settings-dependent diagnostics and code lenses.
const SETTINGS_WAIT: Duration = Duration::from_secs(2);

/// The client capabilities the server's own behaviour depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "one flag per client capability the server reads"
)]
pub(crate) struct ClientSupport {
    /// `workspace.configuration`: the server may pull settings with `workspace/configuration`.
    pub(crate) configuration: bool,
    /// `textDocument.formatting.dynamicRegistration`: yls uses this for formatting and
    /// `didChangeConfiguration` registrations.
    pub(crate) formatting_registers: bool,
    /// `workspace.didChangeWatchedFiles.dynamicRegistration`: yls follows `workspace/didChangeWorkspaceFolders` only
    /// when this is set (`yamlServerInit.js` keys it on that capability).
    pub(crate) workspace_folder_changes: bool,
    /// `textDocument.diagnostic`: the client pulls diagnostics, so the server does not push them
    /// (docs/DIFFERENCES.md entry 2).
    pub(crate) pull_diagnostics: bool,
    /// `workspace.diagnostics.refreshSupport`: the server may send `workspace/diagnostic/refresh`.
    pub(crate) diagnostic_refresh: bool,
    /// `workspace.codeLens.refreshSupport`: the server may send `workspace/codeLens/refresh`.
    pub(crate) code_lens_refresh: bool,
    /// `textDocument.documentSymbol.hierarchicalDocumentSymbolSupport`: symbols are a tree, else a flat list.
    pub(crate) hierarchical_document_symbols: bool,
    /// `textDocument.completion.completionItem.snippetSupport`.
    pub(crate) completion_snippet_support: bool,
    /// Whether completion documentation may use Markdown.
    pub(crate) completion_markdown_support: bool,
    pub(crate) show_document: bool,
}

impl ClientSupport {
    pub(crate) fn from_capabilities(capabilities: &ClientCapabilities) -> Self {
        let configuration = capabilities
            .workspace
            .as_ref()
            .and_then(|workspace| workspace.configuration)
            .unwrap_or(false);
        Self {
            configuration,
            show_document: capabilities
                .window
                .as_ref()
                .and_then(|window| window.show_document.as_ref())
                .is_some_and(|show_document| show_document.support),
            workspace_folder_changes: capabilities
                .workspace
                .as_ref()
                .and_then(|workspace| workspace.did_change_watched_files.as_ref())
                .and_then(|watched| watched.dynamic_registration)
                .unwrap_or(false),
            formatting_registers: formatting_registers(capabilities),
            pull_diagnostics: capabilities
                .text_document
                .as_ref()
                .is_some_and(|text_document| text_document.diagnostic.is_some()),
            diagnostic_refresh: capabilities
                .workspace
                .as_ref()
                .and_then(|workspace| workspace.diagnostics.as_ref())
                .and_then(|diagnostics| diagnostics.refresh_support)
                .unwrap_or(false),
            code_lens_refresh: capabilities
                .workspace
                .as_ref()
                .and_then(|workspace| workspace.code_lens.as_ref())
                .and_then(|code_lens| code_lens.refresh_support)
                .unwrap_or(false),
            hierarchical_document_symbols: capabilities
                .text_document
                .as_ref()
                .and_then(|text_document| text_document.document_symbol.as_ref())
                .and_then(|symbol| symbol.hierarchical_document_symbol_support)
                .unwrap_or(false),
            completion_snippet_support: capabilities
                .text_document
                .as_ref()
                .and_then(|text_document| text_document.completion.as_ref())
                .and_then(|completion| completion.completion_item.as_ref())
                .and_then(|item| item.snippet_support)
                .unwrap_or(false),
            completion_markdown_support: capabilities
                .text_document
                .as_ref()
                .and_then(|text_document| text_document.completion.as_ref())
                .and_then(|completion| completion.completion_item.as_ref())
                .and_then(|item| item.documentation_format.as_ref())
                .is_some_and(|formats| formats.contains(&MarkupKind::Markdown)),
        }
    }
}

/// What the server knows about the client; local tasks get `&mut Session`.
#[derive(Debug)]
pub(crate) struct Session {
    pub(crate) position_encoding: PositionEncoding,
    pub(crate) client: ClientSupport,
    /// Shared with snapshots; a change copies it only while a background task still holds one.
    pub(crate) settings: Arc<Settings>,
    pub(crate) settings_generation: u64,
    /// Requests the server sent to the client and has not seen answered.
    pub(crate) outgoing: Outgoing,
    pub(crate) formatter_registration: FormatterRegistration,
    /// The open documents.
    pub(crate) documents: Documents,
    /// The pending `yaml/resultLimitReached` notifications.
    pub(crate) limit_warnings: LimitWarnings,
    /// `workspace/configuration` requests sent and not answered. Diagnostics wait for them: the settings decide the
    /// schemas, and yls's 200 ms debounce (DIFFERENCES entry 11) usually lets the first pull finish before it validates.
    pub(crate) pulls_in_flight: u32,
    pub(crate) action_settings_configured: bool,
    /// When the oldest unanswered settings pull was sent.
    pub(crate) pull_started: Option<Instant>,
    /// `yaml/supportSchemaSelection` arrived, so settings application sends the store initialized notification.
    pub(crate) schema_selection_supported: bool,
    /// `workspaceFolders` and `rootUri` of `initialize`.
    pub(crate) workspace: Workspace,
    /// Schema associations and the cache of resolved schemas, shared with snapshots.
    pub(crate) schemas: Arc<SchemaState>,
    /// The last json/schemaAssociations payload. Relative paths resolve on each settings apply.
    pub(crate) client_associations: Arc<Value>,
    /// Last applied schema registrations (`settingsHandlers.ts` `schemaSettings`), for `workspace/codeLens/refresh`.
    pub(crate) schema_settings_snapshot: Option<SchemaSettingsSnapshot>,
    /// Requests waiting for in-flight `workspace/configuration` pulls (`codeLensHandler`).
    pending_after_pull: PendingAfterPull,
    /// Background jobs spawned by the running handler; the scheduler takes them after it returns.
    jobs: Jobs,
    /// Dedicated fetch workers for network/disk schema loads (never stalls request/diagnostics pool).
    fetch_tx: Option<Sender<BackgroundJob>>,
    /// Channel back to the main loop when a background fetch finishes.
    internal_tx: Option<Sender<InternalEvent>>,
}

/// The queued jobs; closures have no `Debug`.
#[derive(Default)]
struct Jobs(Vec<BackgroundJob>);

impl std::fmt::Debug for Jobs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} jobs", self.0.len())
    }
}

#[derive(Default)]
struct PendingAfterPull(Vec<(Request, CancelToken, BackgroundRequest)>);

impl std::fmt::Debug for PendingAfterPull {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} deferred", self.0.len())
    }
}

impl Session {
    pub(crate) fn new(
        position_encoding: PositionEncoding,
        client: ClientSupport,
        sender: Sender<Message>,
    ) -> Self {
        let outgoing = Outgoing::new(sender);
        let limit_warnings = LimitWarnings::new(Arc::downgrade(outgoing.sender()));
        let settings = Arc::new(Settings::default());
        let workspace = Workspace::default();
        Self {
            position_encoding,
            client,
            schemas: Arc::new(SchemaState::new(&settings, &workspace, outgoing.content())),
            settings,
            settings_generation: 0,
            workspace,
            client_associations: Arc::new(Value::Null),
            schema_settings_snapshot: None,
            pending_after_pull: PendingAfterPull::default(),
            pulls_in_flight: 0,
            action_settings_configured: false,
            pull_started: None,
            schema_selection_supported: false,
            limit_warnings,
            outgoing,
            formatter_registration: FormatterRegistration::default(),
            documents: Documents::default(),
            jobs: Jobs::default(),
            fetch_tx: None,
            internal_tx: None,
        }
    }

    pub(crate) fn arm_workers(
        &mut self,
        fetch_tx: Sender<BackgroundJob>,
        internal_tx: Sender<InternalEvent>,
    ) {
        self.fetch_tx = Some(fetch_tx);
        self.internal_tx = Some(internal_tx);
    }

    pub(crate) fn internal_sender(&self) -> Option<Sender<InternalEvent>> {
        self.internal_tx.clone()
    }

    /// Queues a job for the worker pool; it starts after the current handler returns.
    pub(crate) fn spawn(&mut self, job: BackgroundJob) {
        self.jobs.0.push(job);
    }

    /// Runs a schema/catalog fetch on the dedicated fetch pool, or skips it when unavailable.
    pub(crate) fn spawn_fetch(&self, job: BackgroundJob) {
        if let Some(fetch_tx) = &self.fetch_tx
            && fetch_tx.send(job).is_ok()
        {
            return;
        }
        tracing::warn!("fetch pool unavailable; skipping fetch job");
    }

    pub(crate) fn take_jobs(&mut self) -> Vec<BackgroundJob> {
        std::mem::take(&mut self.jobs.0)
    }

    /// `codeLensHandler` (yls `languageserver/handlers/languageHandlers.ts`) awaits configuration.
    pub(crate) fn defer_after_pull(
        &mut self,
        request: Request,
        token: CancelToken,
        handler: BackgroundRequest,
    ) {
        self.pending_after_pull.0.push((request, token, handler));
    }

    pub(crate) fn waiting_for_settings(&self) -> bool {
        self.settings_deadline()
            .is_some_and(|deadline| Instant::now() < deadline)
    }

    fn settings_deadline(&self) -> Option<Instant> {
        self.pull_started.map(|started| started + SETTINGS_WAIT)
    }

    pub(crate) fn deferred_settings_deadline(&self) -> Option<Instant> {
        (!self.pending_after_pull.0.is_empty())
            .then_some(self.settings_deadline())
            .flatten()
    }

    pub(crate) fn drop_cancelled_after_pull(&mut self) {
        self.pending_after_pull
            .0
            .retain(|(_, token, _)| !token.is_cancelled());
    }

    pub(crate) fn take_pending_after_pull(
        &mut self,
    ) -> Vec<(Request, CancelToken, BackgroundRequest)> {
        std::mem::take(&mut self.pending_after_pull.0)
    }

    /// Records the initial schema settings snapshot without sending `workspace/codeLens/refresh`.
    pub(crate) fn record_schema_settings(&mut self) {
        self.schema_settings_snapshot = Some(self.schemas.schema_settings_snapshot(
            &self.settings,
            &self.workspace,
            &self.client_associations,
        ));
    }

    /// Compares current schema settings against the last recorded snapshot and sends
    /// `workspace/codeLens/refresh` if they changed (`settingsHandlers.ts` `refreshCodeLens`).
    pub(crate) fn maybe_refresh_code_lens(&mut self) {
        let current = self.schemas.schema_settings_snapshot(
            &self.settings,
            &self.workspace,
            &self.client_associations,
        );
        let changed = self
            .schema_settings_snapshot
            .as_ref()
            .is_some_and(|previous| previous != &current);
        self.schema_settings_snapshot = Some(current);
        if changed && self.client.code_lens_refresh {
            self.outgoing.send(
                Purpose::CodeLensRefresh,
                LspRequestMethod::WorkspaceCodeLensRefresh,
                (),
            );
        }
    }

    /// An immutable, cheap-to-clone view for a background task. Fields that grow large (documents)
    /// are `Arc`ed when they are added, so this stays a few reference-count bumps.
    pub(crate) fn snapshot(&self) -> Snapshot {
        Snapshot {
            position_encoding: self.position_encoding,
            action_settings_configured: self.action_settings_configured,
            show_document: self.client.show_document,
            settings: Arc::clone(&self.settings),
            settings_generation: self.settings_generation,
            schemas: Arc::clone(&self.schemas),
            client: Arc::clone(self.outgoing.content()),
            configuration: self.client.configuration,
            documents: self.documents.clone(),
            hierarchical_document_symbols: self.client.hierarchical_document_symbols,
            completion_snippet_support: self.client.completion_snippet_support,
            completion_markdown_support: self.client.completion_markdown_support,
            limit_warnings: self.limit_warnings.clone(),
        }
    }
}

/// The part of the session a background task may read.
#[derive(Debug, Clone)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "snapshot of negotiated client and session flags"
)]
pub(crate) struct Snapshot {
    pub(crate) position_encoding: PositionEncoding,
    pub(crate) settings: Arc<Settings>,
    pub(crate) settings_generation: u64,
    pub(crate) action_settings_configured: bool,
    pub(crate) show_document: bool,
    pub(crate) schemas: Arc<SchemaState>,
    pub(crate) client: Arc<ClientContent>,
    pub(crate) configuration: bool,
    pub(crate) documents: Documents,
    pub(crate) hierarchical_document_symbols: bool,
    pub(crate) completion_snippet_support: bool,
    pub(crate) completion_markdown_support: bool,
    pub(crate) limit_warnings: LimitWarnings,
}
