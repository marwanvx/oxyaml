//! Requests the server sends to the client, matched with their answers by id.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use crossbeam_channel::{Sender, bounded};
use gen_lsp_types::LspRequestMethod;
use lsp_server::{Message, Notification, Request, RequestId, Response};
use oxyaml_resolver::{ContentClient, CustomSchemaProvider};
use serde::Serialize;
use serde_json::{Value, json};

// shortcut: client schema requests time out after 30 s, make the wait configurable if valid clients need longer.
const CONTENT_TIMEOUT: Duration = Duration::from_secs(30);

/// `connection.sendNotification`: a closed channel means the client is gone, so the result is dropped.
pub(crate) fn notify(sender: &Sender<Message>, method: &str, params: impl Serialize) {
    let _ = sender.send(Notification::new(method.to_owned(), params).into());
}

/// What to do with the answer to an outgoing request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// `workspace/configuration` for the four settings sections.
    PullSettings,
    /// `client/registerCapability`: only a failure is worth a log line.
    Register,
    /// `client/registerCapability` for the formatter; dispose if it was disabled while pending.
    RegisterFormatting(u64),
    /// `workspace/diagnostic/refresh`: only a failure is worth a log line.
    Refresh,
    /// `workspace/codeLens/refresh`: only a failure is worth a log line.
    CodeLensRefresh,
}

#[derive(Debug)]
pub(crate) struct Outgoing {
    sender: Arc<Sender<Message>>,
    next_id: Arc<AtomicI32>,
    pending: HashMap<RequestId, Purpose>,
    content: Arc<ClientContent>,
}

impl Outgoing {
    pub(crate) fn new(sender: Sender<Message>) -> Self {
        let sender = Arc::new(sender);
        let next_id = Arc::new(AtomicI32::new(0));
        Self {
            content: Arc::new(ClientContent::new(
                Arc::downgrade(&sender),
                Arc::clone(&next_id),
                CONTENT_TIMEOUT,
            )),
            sender,
            next_id,
            pending: HashMap::new(),
        }
    }

    /// The schema content requests, shared with the workers.
    pub(crate) fn content(&self) -> &Arc<ClientContent> {
        &self.content
    }

    /// A sender for messages that need no answer (notifications from background tasks).
    pub(crate) fn sender(&self) -> &Arc<Sender<Message>> {
        &self.sender
    }

    /// Sends a request; its answer arrives as a response that [`complete`](Self::complete) matches.
    pub(crate) fn send(
        &mut self,
        purpose: Purpose,
        method: LspRequestMethod<'_>,
        params: impl Serialize,
    ) {
        let id = RequestId::from(self.next_id.fetch_add(1, Ordering::Relaxed));
        let request = Request::new(id.clone(), method.as_str().to_owned(), params);
        if self.sender.send(request.into()).is_ok() {
            self.pending.insert(id, purpose);
        } else {
            tracing::warn!("the client is gone; dropped a request to it");
        }
    }

    /// The purpose of the request `id` answers, once.
    pub(crate) fn complete(&mut self, id: &RequestId) -> Option<Purpose> {
        self.pending.remove(id)
    }
}

/// `vscode/content` requests sent from worker threads. A worker blocks on its own channel; the main loop routes the
/// client's answer to it ([`deliver`](Self::deliver)), so the main loop never waits.
#[derive(Debug)]
pub(crate) struct ClientContent {
    // A detached schema fetch must not keep the transport open after exit.
    sender: Weak<Sender<Message>>,
    next_id: Arc<AtomicI32>,
    waiting: Mutex<HashMap<RequestId, Sender<Result<Value, String>>>>,
    /// `yaml/registerContentRequest` arrived (`yamlSettings.useVSCodeContentRequest`).
    registered: AtomicBool,
    /// `yaml/registerCustomSchemaRequest` arrived.
    custom_provider_registered: AtomicBool,
    /// The server is stopping: every wait ends and no new request is sent.
    closed: AtomicBool,
    timeout: Duration,
}

impl ClientContent {
    fn new(sender: Weak<Sender<Message>>, next_id: Arc<AtomicI32>, timeout: Duration) -> Self {
        Self {
            sender,
            next_id,
            waiting: Mutex::default(),
            registered: AtomicBool::new(false),
            custom_provider_registered: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            timeout,
        }
    }

    fn waiting(
        &self,
    ) -> std::sync::MutexGuard<'_, HashMap<RequestId, Sender<Result<Value, String>>>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn register(&self) {
        self.registered.store(true, Ordering::Relaxed);
    }

    pub(crate) fn register_custom_schema_provider(&self) {
        self.custom_provider_registered
            .store(true, Ordering::Relaxed);
    }

    /// Routes an answer to the worker waiting for it; gives the response back when nobody waits for it.
    pub(crate) fn deliver(&self, response: Response) -> Option<Response> {
        let Some(waiter) = self.waiting().remove(&response.id) else {
            return Some(response);
        };
        let answer = response.response_result.map_err(|error| error.message);
        // The worker may have timed out already.
        let _ = waiter.send(answer);
        None
    }

    /// Ends every wait; used when the server stops so that no worker outlives the session.
    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
        self.waiting().clear();
    }
}

impl ContentClient for ClientContent {
    fn registered(&self) -> bool {
        self.registered.load(Ordering::Relaxed)
    }

    fn content(&self, url: &str) -> Result<String, String> {
        self.request("vscode/content", json!([url]))
            .map(content_text)
    }

    fn custom_content(&self, url: &str) -> Result<String, String> {
        self.request("custom/schema/content", json!([url]))
            .map(content_text)
    }
}

impl ClientContent {
    pub(crate) fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = RequestId::from(self.next_id.fetch_add(1, Ordering::Relaxed));
        let (answer, wait) = bounded(1);
        {
            let mut waiting = self.waiting();
            if self.closed.load(Ordering::Relaxed) {
                return Err("the server is stopping".to_owned());
            }
            waiting.insert(id.clone(), answer);
        }
        let request = Request::new(id.clone(), method.to_owned(), params);
        if self
            .sender
            .upgrade()
            .is_none_or(|sender| sender.send(request.into()).is_err())
        {
            self.waiting().remove(&id);
            return Err("the client is gone".to_owned());
        }
        match wait.recv_timeout(self.timeout) {
            Ok(answer) => answer,
            Err(error) => {
                self.waiting().remove(&id);
                Err(match error {
                    crossbeam_channel::RecvTimeoutError::Timeout => {
                        format!("{method} timed out after {} s", self.timeout.as_secs())
                    }
                    crossbeam_channel::RecvTimeoutError::Disconnected => {
                        "the server is stopping".to_owned()
                    }
                })
            }
        }
    }

    pub(crate) fn fire_request(&self, method: LspRequestMethod<'_>, params: Value) {
        if self.closed.load(Ordering::Relaxed) {
            return;
        }
        let id = RequestId::from(self.next_id.fetch_add(1, Ordering::Relaxed));
        let request = Request::new(id, method.as_str().to_owned(), params);
        if let Some(sender) = self.sender.upgrade() {
            let _ = sender.send(request.into());
        }
    }
}

impl CustomSchemaProvider for ClientContent {
    fn registered(&self) -> bool {
        self.custom_provider_registered.load(Ordering::Relaxed)
    }

    fn schemas(&self, resource: &str) -> Result<Vec<String>, String> {
        self.request("custom/schema/request", json!([resource]))
            .map(|result| match result {
                Value::String(uri) => vec![uri],
                Value::Array(uris) => uris
                    .into_iter()
                    .filter_map(|uri| uri.as_str().map(str::to_owned))
                    .collect(),
                _ => Vec::new(),
            })
    }
}

fn content_text(value: Value) -> String {
    match value {
        Value::String(text) => text,
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    fn client(timeout: Duration) -> (Outgoing, crossbeam_channel::Receiver<Message>) {
        let (sender, receiver) = crossbeam_channel::unbounded();
        let mut outgoing = Outgoing::new(sender);
        Arc::get_mut(&mut outgoing.content).unwrap().timeout = timeout;
        (outgoing, receiver)
    }

    #[test]
    fn the_answer_reaches_the_waiting_worker() {
        let (outgoing, sent) = client(Duration::from_secs(10));
        let content = outgoing.content();
        let worker = {
            let content = Arc::clone(content);
            thread::spawn(move || content.content("https://x/s.json"))
        };
        let Ok(Message::Request(request)) = sent.recv() else {
            panic!("a request was sent");
        };
        assert_eq!(request.method, "vscode/content");
        assert_eq!(request.params, json!(["https://x/s.json"]));
        assert!(
            content
                .deliver(Response::new_ok(request.id.clone(), "{}"))
                .is_none()
        );
        assert_eq!(worker.join().expect("worker"), Ok("{}".to_owned()));
        // an answer nobody waits for is given back
        assert!(
            content
                .deliver(Response::new_ok(request.id, "{}"))
                .is_some()
        );
    }

    #[test]
    fn a_client_that_never_answers_does_not_hold_the_worker() {
        let (outgoing, _sent) = client(Duration::from_millis(50));
        let content = outgoing.content();
        let answer = content.content("https://x/s.json");
        assert!(answer.is_err_and(|message| message.contains("timed out")));
        assert!(content.waiting().is_empty());
    }

    #[test]
    fn closing_ends_the_wait_at_once() {
        let (outgoing, sent) = client(Duration::from_secs(600));
        let content = outgoing.content();
        let worker = {
            let content = Arc::clone(content);
            thread::spawn(move || content.content("https://x/s.json"))
        };
        let _ = sent.recv();
        content.close();
        assert!(worker.join().expect("worker").is_err());
        assert!(content.content("https://x/other.json").is_err());
    }

    #[test]
    fn an_error_answer_is_its_message() {
        let (outgoing, sent) = client(Duration::from_secs(10));
        let content = outgoing.content();
        let worker = {
            let content = Arc::clone(content);
            thread::spawn(move || content.content("https://x/s.json"))
        };
        let Ok(Message::Request(request)) = sent.recv() else {
            panic!("a request was sent");
        };
        let error = Response::new_err(request.id, -32603, "offline".to_owned());
        assert!(content.deliver(error).is_none());
        assert_eq!(worker.join().expect("worker"), Err("offline".to_owned()));
    }

    #[test]
    fn custom_schema_provider_sends_the_resource_as_one_parameter() {
        let (outgoing, sent) = client(Duration::from_secs(10));
        let content = outgoing.content();
        content.register_custom_schema_provider();
        let worker = {
            let content = Arc::clone(content);
            thread::spawn(move || content.schemas("file:///workspace/manifest.yaml"))
        };
        let Ok(Message::Request(request)) = sent.recv() else {
            panic!("a custom schema request was sent");
        };
        assert_eq!(request.method, "custom/schema/request");
        assert_eq!(request.params, json!(["file:///workspace/manifest.yaml"]));
        assert!(
            content
                .deliver(Response::new_ok(request.id, vec!["foo://bar/schema.json"],))
                .is_none()
        );
        assert_eq!(
            worker.join().expect("worker"),
            Ok(vec!["foo://bar/schema.json".to_owned()])
        );
    }
}
