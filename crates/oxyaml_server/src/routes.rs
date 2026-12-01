//! Which handler serves a method, and on which side of the scheduler it runs.

use gen_lsp_types::{LspNotificationMethod, LspRequestMethod};
use serde_json::Value;

use crate::cancel::CancelToken;
use crate::diagnostics;
use crate::document_sync;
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
    allow(dead_code, reason = "the first request handlers arrive with M1")
)]
pub(crate) enum RequestRoute {
    Local(LocalRequest),
    Background(BackgroundRequest),
}

#[cfg_attr(
    not(feature = "test-requests"),
    allow(unused_variables, reason = "the first request handlers arrive with M1")
)]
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
    #[cfg(feature = "test-requests")]
    if let Some(route) = crate::test_requests::request_route(method) {
        return Some(route);
    }
    None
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
        #[cfg(feature = "test-requests")]
        method => crate::test_requests::notification_route(method),
        #[cfg(not(feature = "test-requests"))]
        _ => None,
    }
}
