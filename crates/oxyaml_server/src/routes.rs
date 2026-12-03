//! Which handler serves a method, and on which side of the scheduler it runs.

use gen_lsp_types::{LspNotificationMethod, LspRequestMethod};
use serde_json::Value;

use crate::cancel::CancelToken;
use crate::code_actions;
use crate::code_lens;
use crate::commands;
use crate::completion;
use crate::diagnostics;
use crate::document_sync;
use crate::formatting;
use crate::hover;
use crate::navigation;
use crate::on_type;
use crate::schema_protocol;
use crate::session::{Session, Snapshot};
use crate::settings_intake;
use crate::structure;

/// What a request handler returns: the result, or the error to answer with.
pub(crate) type HandlerResult = Result<Value, lsp_server::ResponseError>;

/// Runs on the main loop with exclusive access to the session (changes, settings).
pub(crate) type LocalRequest = fn(&mut Session, Value) -> HandlerResult;
/// Runs on the pool over a snapshot (diagnostics, completion, hover, ...).
pub(crate) type BackgroundRequest = fn(&Snapshot, &CancelToken, Value) -> HandlerResult;
/// Notifications always run on the main loop, in arrival order; slow follow-up work is spawned
/// from them as background tasks.
pub(crate) type LocalNotification = fn(&mut Session, &Value);

#[cfg_attr(
    not(feature = "test-requests"),
    allow(
        dead_code,
        reason = "no local request handler yet; the test requests have one"
    )
)]
pub(crate) enum RequestRoute {
    Local(LocalRequest),
    Background(BackgroundRequest),
}

pub(crate) fn request_route(method: LspRequestMethod<'_>) -> Option<RequestRoute> {
    if method == LspRequestMethod::TextDocumentDiagnostic {
        return Some(RequestRoute::Background(diagnostics::pull));
    }
    if method == LspRequestMethod::TextDocumentDocumentSymbol {
        return Some(RequestRoute::Background(structure::document_symbol));
    }
    if method == LspRequestMethod::TextDocumentFoldingRange {
        return Some(RequestRoute::Background(structure::folding_range));
    }
    if method == LspRequestMethod::TextDocumentSelectionRange {
        return Some(RequestRoute::Background(structure::selection_range));
    }
    if method == LspRequestMethod::TextDocumentHover {
        return Some(RequestRoute::Background(hover::hover));
    }
    if method == LspRequestMethod::TextDocumentCompletion {
        return Some(RequestRoute::Background(completion::complete));
    }
    if method == LspRequestMethod::TextDocumentDefinition {
        return Some(RequestRoute::Background(navigation::definition));
    }
    if method == LspRequestMethod::TextDocumentPrepareRename {
        return Some(RequestRoute::Background(navigation::prepare_rename));
    }
    if method == LspRequestMethod::TextDocumentRename {
        return Some(RequestRoute::Background(navigation::rename));
    }
    if method == LspRequestMethod::TextDocumentDocumentLink {
        return Some(RequestRoute::Background(navigation::document_link));
    }
    if method == LspRequestMethod::TextDocumentCodeAction {
        return Some(RequestRoute::Background(code_actions::code_action_handler));
    }
    if method == LspRequestMethod::WorkspaceExecuteCommand {
        return Some(RequestRoute::Background(commands::execute_command));
    }
    if method == LspRequestMethod::TextDocumentFormatting {
        return Some(RequestRoute::Background(formatting::formatter_handler));
    }
    if method == LspRequestMethod::TextDocumentOnTypeFormatting {
        return Some(RequestRoute::Background(on_type::format_on_type));
    }
    if method == LspRequestMethod::TextDocumentCodeLens {
        return Some(RequestRoute::Background(code_lens::code_lens));
    }
    if method == LspRequestMethod::CodeLensResolve {
        return Some(RequestRoute::Background(code_lens::code_lens_resolve));
    }
    if method == LspRequestMethod::Custom("yaml/get/jsonSchema") {
        return Some(RequestRoute::Background(schema_protocol::get_schema));
    }
    if method == LspRequestMethod::Custom("yaml/get/all/jsonSchemas") {
        return Some(RequestRoute::Background(schema_protocol::get_all_schemas));
    }
    if method == LspRequestMethod::Custom("json/schema/modify") {
        return Some(RequestRoute::Background(schema_protocol::modify_schema));
    }
    #[cfg(feature = "test-requests")]
    if let Some(route) = crate::test_requests::request_route(method) {
        return Some(route);
    }
    None
}

fn register_content_request(session: &mut Session, _params: &Value) {
    session.outgoing.content().register();
}

/// `dynamicSchemaRequestHandler`: register the client's `custom/schema/request` callback.
fn register_custom_schema_request(session: &mut Session, _params: &Value) {
    session.outgoing.content().register_custom_schema_provider();
}

pub(crate) fn notification_route(method: LspNotificationMethod<'_>) -> Option<LocalNotification> {
    match method {
        LspNotificationMethod::Initialized => Some(settings_intake::initialized),
        LspNotificationMethod::TextDocumentDidOpen => Some(document_sync::did_open),
        LspNotificationMethod::TextDocumentDidChange => Some(document_sync::did_change),
        LspNotificationMethod::TextDocumentDidClose => Some(document_sync::did_close),
        LspNotificationMethod::WorkspaceDidChangeConfiguration => {
            Some(settings_intake::did_change_configuration)
        }
        LspNotificationMethod::WorkspaceDidChangeWorkspaceFolders => {
            Some(settings_intake::did_change_workspace_folders)
        }
        LspNotificationMethod::WorkspaceDidChangeWatchedFiles => {
            Some(crate::schemas::did_change_watched_files)
        }
        LspNotificationMethod::Custom("json/schemaAssociations") => {
            Some(settings_intake::schema_associations)
        }
        // `VSCodeContentRequestRegistration`: schemas behind http(s) are asked of the client from now on.
        LspNotificationMethod::Custom("yaml/registerContentRequest") => {
            Some(register_content_request)
        }
        LspNotificationMethod::Custom("yaml/registerCustomSchemaRequest") => {
            Some(register_custom_schema_request)
        }
        LspNotificationMethod::Custom("yaml/supportSchemaSelection") => {
            Some(schema_protocol::support_schema_selection)
        }
        #[cfg(feature = "test-requests")]
        method => crate::test_requests::notification_route(method),
        #[cfg(not(feature = "test-requests"))]
        _ => None,
    }
}
