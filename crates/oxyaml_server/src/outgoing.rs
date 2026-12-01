//! Requests the server sends to the client, matched with their answers by id.

use std::collections::HashMap;

use crossbeam_channel::Sender;
use gen_lsp_types::LspRequestMethod;
use lsp_server::{Message, Notification, Request, RequestId};
use serde::Serialize;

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
    /// `workspace/diagnostic/refresh`: only a failure is worth a log line.
    Refresh,
}

#[derive(Debug)]
pub(crate) struct Outgoing {
    sender: Sender<Message>,
    next_id: i32,
    pending: HashMap<RequestId, Purpose>,
}

impl Outgoing {
    pub(crate) fn new(sender: Sender<Message>) -> Self {
        Self {
            sender,
            next_id: 0,
            pending: HashMap::new(),
        }
    }

    /// A sender for messages that need no answer (notifications from background tasks).
    pub(crate) fn sender(&self) -> Sender<Message> {
        self.sender.clone()
    }

    /// Sends a request; its answer arrives as a response that [`complete`](Self::complete) matches.
    pub(crate) fn send(
        &mut self,
        purpose: Purpose,
        method: LspRequestMethod<'_>,
        params: impl Serialize,
    ) {
        let id = RequestId::from(self.next_id);
        self.next_id = self.next_id.wrapping_add(1);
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
