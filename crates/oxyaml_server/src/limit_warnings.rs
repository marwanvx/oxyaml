//! `yaml/resultLimitReached`: yls's `onResultLimitExceeded` / `cancelLimitExceededWarnings`
//! (`languageserver/handlers/languageHandlers.js`). The first feature that hits its limit on a document starts a 2 s
//! timer, every further one adds its name and restarts the timer, and when it ends one notification names them all.
//! After that the document is silent until the process ends: yls keeps the fired entry and only deletes a pending one
//! on a content change or close. The text goes out as a one-element array: vscode-jsonrpc wraps a lone string parameter
//! of a `NotificationType` that way, and the oracle's notification carries `["..."]`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use gen_lsp_types::Uri;
use lsp_server::{Message, Notification};
use serde_json::Value;

const DELAY: Duration = Duration::from_millis(2000);
const METHOD: &str = "yaml/resultLimitReached";

#[derive(Debug)]
struct Pending {
    id: u64,
    features: Vec<&'static str>,
    deadline: Instant,
    limit: u32,
    fired: bool,
}

#[derive(Debug, Default)]
struct State {
    next_id: u64,
    by_uri: HashMap<Uri, Pending>,
}

/// Shared by the main loop (which cancels) and the workers (which report).
#[derive(Debug, Clone)]
pub(crate) struct LimitWarnings {
    sender: Sender<Message>,
    state: Arc<Mutex<State>>,
}

impl LimitWarnings {
    pub(crate) fn new(sender: Sender<Message>) -> Self {
        Self {
            sender,
            state: Arc::default(),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `onResultLimitExceeded(uri, limit, feature)()`.
    pub(crate) fn exceeded(&self, uri: &Uri, limit: u32, feature: &'static str) {
        let mut state = self.state();
        let now = Instant::now();
        if let Some(pending) = state.by_uri.get_mut(uri) {
            if pending.fired {
                return;
            }
            if !pending.features.contains(&feature) {
                pending.features.push(feature);
            }
            pending.deadline = now + DELAY;
            return;
        }
        state.next_id += 1;
        let id = state.next_id;
        state.by_uri.insert(
            uri.clone(),
            Pending {
                id,
                features: vec![feature],
                deadline: now + DELAY,
                limit,
                fired: false,
            },
        );
        drop(state);
        let this = self.clone();
        let uri = uri.clone();
        let spawned = thread::Builder::new()
            .name("oxyaml-limit-warning".to_owned())
            .stack_size(256 << 10)
            .spawn(move || this.wait_and_send(&uri, id));
        if spawned.is_err() {
            tracing::warn!("could not start the result limit timer");
        }
    }

    /// A content change or close: a warning that has not fired yet is dropped.
    pub(crate) fn cancel(&self, uri: &Uri) {
        let mut state = self.state();
        if state.by_uri.get(uri).is_some_and(|pending| !pending.fired) {
            state.by_uri.remove(uri);
        }
    }

    fn wait_and_send(&self, uri: &Uri, id: u64) {
        loop {
            let wait = {
                let mut state = self.state();
                let Some(pending) = state.by_uri.get_mut(uri).filter(|p| p.id == id) else {
                    return;
                };
                let now = Instant::now();
                if now >= pending.deadline {
                    pending.fired = true;
                    let message = format!(
                        "{}: For performance reasons, {} have been limited to {} items.",
                        basename(uri),
                        pending.features.join(" and "),
                        pending.limit
                    );
                    drop(state);
                    let notification = Notification::new(
                        METHOD.to_owned(),
                        Value::Array(vec![Value::String(message)]),
                    );
                    // A closed channel means the client is gone.
                    let _ = self.sender.send(notification.into());
                    return;
                }
                pending.deadline - now
            };
            thread::sleep(wait);
        }
    }
}

/// `path.basename(uri)` of the uri as text.
fn basename(uri: &Uri) -> String {
    Path::new(uri.as_str().trim_end_matches('/'))
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}
