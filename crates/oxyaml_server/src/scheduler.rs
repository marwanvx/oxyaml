//! Local and background tasks.
//!
//! * **Local** tasks run on the main loop with `&mut Session`, one at a time, in arrival order.
//! * **Background** tasks run on a small thread pool over an immutable [`Snapshot`] and poll a
//!   [`CancelToken`].
//! * Every handler runs inside `catch_unwind`: a panic is logged, the request is answered with
//!   `InternalError`, and the server keeps serving. A local handler that panics may leave the
//!   session half-updated; handlers must change the session last, after anything that can fail.
//! * Each request id gets exactly one response. [`Responder`] removes the id from its pending
//!   table before sending, so whichever of "handler finished" and "client cancelled" removes it
//!   first answers, and the other is dropped.

use std::collections::HashMap;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use crossbeam_channel::{Receiver, Sender, unbounded};
use gen_lsp_types::{LspNotificationMethod, LspRequestMethod, Uri};
use lsp_server::{ErrorCode, Message, Notification, Request, RequestId, Response, ResponseError};
use serde_json::Value;

use crate::cancel::CancelToken;
use crate::routes::{
    BackgroundRequest, HandlerResult, RequestRoute, notification_route, request_route,
};
use crate::session::{InternalEvent, Session};
use crate::settings_intake;

type Job = Box<dyn FnOnce() + Send>;

/// Stack of a worker thread. `oxyaml_syntax` recurses once per nesting level (it allows 500 levels of collections
/// and 6,000 nested alias conversions) and needs about 20 KiB a level; the pages are only committed when used.
pub const WORKER_STACK: usize = 64 << 20;

/// Answers requests exactly once and cancels the ones still pending.
struct Responder {
    sender: Sender<Message>,
    pending: Mutex<HashMap<RequestId, CancelToken>>,
}

impl Responder {
    fn pending(&self) -> std::sync::MutexGuard<'_, HashMap<RequestId, CancelToken>> {
        // A poisoned lock only means a thread panicked elsewhere; the map is still consistent.
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn register(&self, id: RequestId) -> CancelToken {
        let token = CancelToken::new();
        self.pending().insert(id, token.clone());
        token
    }

    /// Sends the response unless the request was already answered (cancelled).
    fn respond(&self, id: RequestId, response_result: HandlerResult) {
        if self.pending().remove(&id).is_some() {
            self.send(Response {
                id,
                response_result,
            });
        }
    }

    /// Answers a pending request with `RequestCancelled` and cancels its token.
    fn cancel(&self, id: &RequestId) {
        let token = self.pending().remove(id);
        if let Some(token) = token {
            token.cancel();
            tracing::debug!(%id, "request cancelled");
            self.send(Response {
                id: id.clone(),
                response_result: Err(error(ErrorCode::RequestCanceled, "Request cancelled.")),
            });
        }
    }

    /// Cancels every pending token without answering (shutdown: the client stopped listening).
    fn cancel_all(&self) {
        for (_, token) in self.pending().drain() {
            token.cancel();
        }
    }

    fn send(&self, response: Response) {
        // A closed channel means the client is gone; the main loop notices on its next read.
        let _ = self.sender.send(response.into());
    }
}

pub(crate) fn error(code: ErrorCode, message: &str) -> ResponseError {
    ResponseError {
        code: code as i32,
        message: message.to_owned(),
        data: None,
    }
}

/// Fixed-size pool of worker threads fed by one channel.
struct Pool {
    jobs: Option<Sender<Job>>,
    workers: Vec<JoinHandle<()>>,
}

impl Pool {
    fn new(
        size: usize,
        name_prefix: &str,
        guarded_label: Option<&'static str>,
    ) -> io::Result<Self> {
        let (jobs, queue) = unbounded::<Job>();
        let workers = (0..size)
            .map(|index| {
                let queue: Receiver<Job> = queue.clone();
                thread::Builder::new()
                    .name(format!("{name_prefix}-{index}"))
                    .stack_size(WORKER_STACK)
                    .spawn(move || {
                        queue.into_iter().for_each(|job| match guarded_label {
                            Some(label) => {
                                let _ = catch_handler(label, job);
                            }
                            None => job(),
                        });
                    })
            })
            .collect::<io::Result<Vec<_>>>()?;
        Ok(Self {
            jobs: Some(jobs),
            workers,
        })
    }

    fn sender(&self) -> Option<Sender<Job>> {
        self.jobs.clone()
    }

    fn execute(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            // Workers only stop after `close`, so the queue is open here.
            let _ = jobs.send(job);
        }
    }

    /// Lets the workers finish their queue, then waits for them.
    fn close(&mut self) {
        drop(self.jobs.take());
        for worker in self.workers.drain(..) {
            // Handlers run under `catch_unwind`, so a worker only ends by its channel closing.
            let _ = worker.join();
        }
    }
}

/// Dispatches requests and notifications to local or background handlers.
pub(crate) struct Scheduler {
    responder: Arc<Responder>,
    pool: Pool,
    fetch_pool: Pool,
}

impl Scheduler {
    /// Two workers at least, so one blocked task never starves the rest; eight at most.
    pub(crate) fn new(sender: Sender<Message>) -> io::Result<Self> {
        let size = thread::available_parallelism()
            .map_or(2, usize::from)
            .clamp(2, 8);
        Ok(Self {
            responder: Arc::new(Responder {
                sender,
                pending: Mutex::default(),
            }),
            pool: Pool::new(size, "oxyaml-worker", None)?,
            fetch_pool: Pool::new(4, "oxyaml-fetch", Some("schema fetch"))?,
        })
    }

    pub(crate) fn fetch_sender(&self) -> Sender<Job> {
        self.fetch_pool
            .sender()
            .expect("fetch pool is open until stop")
    }

    pub(crate) fn request(&self, session: &mut Session, request: Request) {
        let Request { id, method, params } = request;
        let Some(route) = request_route(LspRequestMethod::from(method.as_str())) else {
            tracing::debug!(%method, "request has no handler");
            let message = oxyaml_ide::messages::unhandled_method(&method);
            self.responder.send(Response {
                id,
                response_result: Err(error(ErrorCode::MethodNotFound, &message)),
            });
            return;
        };
        let method_kind = LspRequestMethod::from(method.as_str());
        let token = self.responder.register(id.clone());
        match route {
            RequestRoute::Local(handler) => {
                let result = guarded(&method, &id, || handler(session, params));
                self.responder.respond(id, result);
            }
            RequestRoute::Background(handler) => {
                if method_kind == LspRequestMethod::TextDocumentCodeLens
                    && session.waiting_for_settings()
                {
                    session.defer_after_pull(Request { id, method, params }, token, handler);
                    return;
                }
                self.dispatch_background(session, Request { id, method, params }, token, handler);
            }
        }
    }

    fn dispatch_background(
        &self,
        session: &Session,
        request: Request,
        token: CancelToken,
        handler: BackgroundRequest,
    ) {
        let Request { id, method, params } = request;
        // These handlers may wait for schema I/O, including the schema picker's descriptions.
        let pool = match LspRequestMethod::from(method.as_str()) {
            LspRequestMethod::TextDocumentDiagnostic
            | LspRequestMethod::TextDocumentCompletion
            | LspRequestMethod::TextDocumentHover
            | LspRequestMethod::TextDocumentCodeLens
            | LspRequestMethod::Custom(
                "yaml/get/jsonSchema" | "yaml/get/all/jsonSchemas" | "json/schema/modify",
            ) => &self.fetch_pool,
            _ => &self.pool,
        };
        let snapshot = session.snapshot();
        let responder = Arc::downgrade(&self.responder);
        pool.execute(Box::new(move || {
            // Cancelled while queued: already answered, nothing to compute.
            if token.is_cancelled() {
                return;
            }
            let result = guarded(&method, &id, || handler(&snapshot, &token, params));
            if let Some(responder) = responder.upgrade() {
                responder.respond(id, result);
            }
        }));
    }

    pub(crate) fn notification(&self, session: &mut Session, notification: Notification) {
        let Notification { method, params } = notification;
        let method_kind = LspNotificationMethod::from(method.as_str());
        if method_kind == LspNotificationMethod::CancelRequest {
            if let Some(id) = request_id(&params) {
                self.responder.cancel(&id);
                session.drop_cancelled_after_pull();
            }
            return;
        }
        if let Some(handler) = notification_route(method_kind) {
            // A panic is logged by `catch_handler`; a notification has nobody to answer.
            let started = Instant::now();
            let _ = catch_handler(&method, || handler(session, &params));
            tracing::debug!(%method, elapsed = ?started.elapsed(), "notification handled");
            self.run_jobs(session, &method);
        }
    }

    /// An answer to a request the server sent; runs on the main loop like a notification.
    pub(crate) fn response(&self, session: &mut Session, response: Response) {
        // A worker waits for the answer to a `vscode/content` request; it is not the main loop's.
        let Some(response) = session.outgoing.content().deliver(response) else {
            return;
        };
        let _ = catch_handler("a response from the client", || {
            settings_intake::response(session, response);
        });
        self.flush_deferred(session);
        self.run_jobs(session, "a response from the client");
    }

    pub(crate) fn flush_deferred(&self, session: &mut Session) {
        if session.waiting_for_settings() {
            return;
        }
        for (request, token, handler) in session.take_pending_after_pull() {
            self.dispatch_background(session, request, token, handler);
        }
    }

    /// Handles a completion notification from a worker on the main loop.
    pub(crate) fn internal(&self, session: &mut Session, event: InternalEvent) {
        let _ = catch_handler("internal event", || match event {
            InternalEvent::Diagnostics(event) => event.apply(session),
            InternalEvent::CatalogLoaded { state } => {
                if state
                    .upgrade()
                    .is_some_and(|state| Arc::ptr_eq(&state, &session.schemas))
                {
                    if session.schemas.catalog_non_empty() {
                        session.maybe_refresh_code_lens();
                    }
                    crate::diagnostics::revalidate_all(session);
                }
            }
            InternalEvent::SchemaLoaded {
                state,
                configuration,
                waiters,
            } => {
                let Some(state) = state.upgrade() else {
                    return;
                };
                let Some(configuration) = configuration.upgrade() else {
                    return;
                };
                if !Arc::ptr_eq(&state, &session.schemas) || !state.is_configuration(&configuration)
                {
                    return;
                }
                for waiter in waiters {
                    let Ok(uri) = waiter.resource.parse::<Uri>() else {
                        continue;
                    };
                    let Some(doc) = session.documents.get(&uri) else {
                        continue;
                    };
                    if doc.id() == waiter.document_id && !doc.is_published() {
                        crate::diagnostics::schedule(session, &uri);
                    }
                }
            }
        });
        self.run_jobs(session, "internal event");
    }

    /// Hands the jobs a handler spawned to the pool.
    fn run_jobs(&self, session: &mut Session, method: &str) {
        for job in session.take_jobs() {
            let method = method.to_owned();
            // A panic in a background job is logged; it must not end the worker.
            self.pool.execute(Box::new(move || {
                let _ = catch_handler(&method, job);
            }));
        }
    }

    /// Cancels what is pending and waits for the workers. Handlers poll their token, so this
    /// returns once they notice; a handler that never polls delays the exit.
    pub(crate) fn stop(mut self) {
        self.responder.cancel_all();
        self.pool.close();
        // Drop the fetch queue without joining so an in-flight network timeout does not stall exit.
        drop(self.fetch_pool.jobs.take());
    }
}

/// The `id` of a `$/cancelRequest`: a number or a string.
fn request_id(params: &Value) -> Option<RequestId> {
    match &params["id"] {
        Value::Number(number) => number
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .map(RequestId::from),
        Value::String(text) => Some(RequestId::from(text.clone())),
        _ => None,
    }
}

/// Runs a request handler; a panic becomes an `InternalError` answer.
fn guarded(method: &str, id: &RequestId, handler: impl FnOnce() -> HandlerResult) -> HandlerResult {
    let started = Instant::now();
    let result = catch_handler(method, handler).unwrap_or_else(|| {
        Err(error(
            ErrorCode::InternalError,
            "Internal error: the handler panicked.",
        ))
    });
    tracing::debug!(%method, %id, ok = result.is_ok(), elapsed = ?started.elapsed(), "request handled");
    result
}

/// Runs a handler, logging a panic instead of unwinding into the server.
fn catch_handler<T>(method: &str, handler: impl FnOnce() -> T) -> Option<T> {
    match catch_unwind(AssertUnwindSafe(handler)) {
        Ok(value) => Some(value),
        Err(payload) => {
            let reason = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("non-string panic payload");
            tracing::error!(%method, %reason, "handler panicked");
            None
        }
    }
}
