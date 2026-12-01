//! Requests that exist only to test the scheduler. Compiled only with the `test-requests`
//! feature, which the `oxyaml` integration tests enable through a dev-dependency; a normal build
//! of the binary does not contain them.

#![allow(
    clippy::unnecessary_wraps,
    clippy::needless_pass_by_value,
    reason = "the signatures are fixed by the handler types in routes.rs"
)]

use std::time::{Duration, Instant};

use gen_lsp_types::{LspNotificationMethod, LspRequestMethod, Uri};
use lsp_server::{ErrorCode, ResponseError};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::cancel::CancelToken;
use crate::routes::{HandlerResult, LocalNotification, RequestRoute};
use crate::session::{Session, Snapshot};

const ECHO: &str = "oxyaml/test/echo";
const BLOCK: &str = "oxyaml/test/block";
const DOCUMENT: &str = "oxyaml/test/document";
const SETTINGS: &str = "oxyaml/test/settings";
const PANIC: &str = "oxyaml/test/panic";
const PANIC_IN_BACKGROUND: &str = "oxyaml/test/panicInBackground";
const PANIC_NOTIFICATION: &str = "oxyaml/test/panicNotification";

pub(crate) fn request_route(method: LspRequestMethod<'_>) -> Option<RequestRoute> {
    let LspRequestMethod::Custom(name) = method else {
        return None;
    };
    match name {
        ECHO => Some(RequestRoute::Local(echo)),
        DOCUMENT => Some(RequestRoute::Local(document)),
        SETTINGS => Some(RequestRoute::Local(settings)),
        PANIC => Some(RequestRoute::Local(panic_local)),
        BLOCK => Some(RequestRoute::Background(block)),
        PANIC_IN_BACKGROUND => Some(RequestRoute::Background(panic_background)),
        _ => None,
    }
}

pub(crate) fn notification_route(method: LspNotificationMethod<'_>) -> Option<LocalNotification> {
    match method {
        LspNotificationMethod::Custom(PANIC_NOTIFICATION) => Some(panic_notification),
        _ => None,
    }
}

/// `{text, version}` of the open document `params.uri`, or null.
fn document(session: &mut Session, params: Value) -> HandlerResult {
    let uri = Uri::deserialize(&params["uri"]).map_err(|error| ResponseError {
        code: ErrorCode::InvalidParams as i32,
        message: error.to_string(),
        data: None,
    })?;
    Ok(session.documents.get(&uri).map_or(
        Value::Null,
        |document| json!({"text": document.text(), "version": document.version()}),
    ))
}

/// The effective settings as JSON.
fn settings(session: &mut Session, _params: Value) -> HandlerResult {
    serde_json::to_value(&*session.settings).map_err(|error| ResponseError {
        code: ErrorCode::InternalError as i32,
        message: error.to_string(),
        data: None,
    })
}

/// Answers with its params, on the main loop.
fn echo(_session: &mut Session, params: Value) -> HandlerResult {
    Ok(params)
}

fn panic_local(_session: &mut Session, _params: Value) -> HandlerResult {
    panic!("test panic in a local request");
}

fn panic_background(_snapshot: &Snapshot, _token: &CancelToken, _params: Value) -> HandlerResult {
    panic!("test panic in a background request");
}

fn panic_notification(_session: &mut Session, _params: &Value) {
    panic!("test panic in a notification");
}

/// Polls its token until cancelled or `timeoutMs` (default 30 s) passes; the answer says which.
fn block(_snapshot: &Snapshot, token: &CancelToken, params: Value) -> HandlerResult {
    let timeout = Duration::from_millis(params["timeoutMs"].as_u64().unwrap_or(30_000));
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if token.is_cancelled() {
            return Ok(json!("cancelled"));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Ok(json!("timeout"))
}
