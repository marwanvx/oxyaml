//! Logging: `tracing` events go to stderr and, once the client has the `initialize` answer, to the
//! client as `window/logMessage`.
//!
//! * `OXYAML_LOG` takes `RUST_LOG` syntax (`debug`, `oxyaml_server=debug,warn`). Unset, empty or
//!   invalid means [`DEFAULT_FILTER`]; an invalid value is reported once on stderr.
//! * stderr gets every event the filter lets through.
//! * The client gets those events too, but only INFO and more severe, so `OXYAML_LOG=debug` does
//!   not flood an editor's output panel with per-request lines.
//! * `DEFAULT_FILTER` is `warn`: yls tells its client only about failures (`console.error`) and
//!   the odd diagnostic line, never about each request.

use std::cell::Cell;
use std::fmt::Write as _;
use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use crossbeam_channel::Sender;
use gen_lsp_types::{LogMessageParams, LspNotificationMethod, MessageType};
use lsp_server::{Message, Notification};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::{EnvFilter, Layer, Registry};

/// The environment variable that sets the log level.
pub const LOG_ENV: &str = "OXYAML_LOG";
/// The filter used when `OXYAML_LOG` is unset or invalid.
pub const DEFAULT_FILTER: &str = "warn";

thread_local! {
    /// Set while this thread forwards an event, so logging from inside the forwarding path ends
    /// there instead of recursing.
    static FORWARDING: Cell<bool> = const { Cell::new(false) };
}

/// The switch that lets log events reach the client. Cloning shares it.
#[derive(Debug, Clone, Default)]
pub struct ClientLog {
    sender: Arc<Mutex<Option<Sender<Message>>>>,
}

impl ClientLog {
    /// Starts forwarding to the client; call after the `initialize` answer is sent.
    pub(crate) fn arm(&self, sender: Sender<Message>) {
        *self.slot() = Some(sender);
    }

    /// Stops forwarding and drops the sender, which the transport's writer thread needs to end.
    pub(crate) fn disarm(&self) {
        *self.slot() = None;
    }

    fn slot(&self) -> std::sync::MutexGuard<'_, Option<Sender<Message>>> {
        self.sender.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn sender(&self) -> Option<Sender<Message>> {
        self.slot().clone()
    }
}

/// Sets up the global subscriber from `OXYAML_LOG` and returns the client switch.
/// A second call (a subscriber is already set) keeps the first one.
#[must_use]
pub fn init() -> ClientLog {
    let client_log = ClientLog::default();
    let (filter, problem) = filter_from(std::env::var(LOG_ENV));
    let subscriber = Registry::default()
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(io::stderr)
                .with_ansi(false)
                .with_target(false),
        )
        .with(ClientLayer {
            log: client_log.clone(),
        });
    // Not `try_init`: that would also install the `log` bridge, and lsp-server's `log` output dumps
    // whole messages at debug.
    if tracing::subscriber::set_global_default(subscriber).is_ok()
        && let Some(problem) = problem
    {
        tracing::warn!("{problem}");
    }
    client_log
}

/// The filter for the value of `OXYAML_LOG`, and what to tell the user when it was rejected.
fn filter_from(value: Result<String, std::env::VarError>) -> (EnvFilter, Option<String>) {
    let default = || EnvFilter::new(DEFAULT_FILTER);
    match value {
        Err(std::env::VarError::NotPresent) => (default(), None),
        Err(std::env::VarError::NotUnicode(_)) => (
            default(),
            Some(format!(
                "{LOG_ENV} is not valid unicode; using the default filter '{DEFAULT_FILTER}'"
            )),
        ),
        Ok(text) if text.trim().is_empty() => (default(), None),
        Ok(text) => match EnvFilter::try_new(&text) {
            Ok(filter) => (filter, None),
            Err(error) => (
                default(),
                Some(format!(
                    "{LOG_ENV}='{text}' is not a valid filter ({error}); using the default filter '{DEFAULT_FILTER}'"
                )),
            ),
        },
    }
}

/// Forwards INFO and more severe events to the client as `window/logMessage`.
struct ClientLayer {
    log: ClientLog,
}

impl<S: Subscriber> Layer<S> for ClientLayer {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let level = *event.metadata().level();
        if level > Level::INFO {
            return;
        }
        let Some(sender) = self.log.sender() else {
            return;
        };
        if FORWARDING.replace(true) {
            return;
        }
        let mut text = MessageText::default();
        event.record(&mut text);
        let params = LogMessageParams {
            kind: message_type(level),
            message: text.0,
        };
        let notification = Notification::new(
            LspNotificationMethod::WindowLogMessage.as_str().to_owned(),
            params,
        );
        // A closed channel means the client is gone; there is nobody to tell.
        let _ = sender.send(notification.into());
        FORWARDING.set(false);
    }
}

fn message_type(level: Level) -> MessageType {
    match level {
        Level::ERROR => MessageType::Error,
        Level::WARN => MessageType::Warning,
        Level::INFO => MessageType::Info,
        _ => MessageType::Log,
    }
}

/// The event's message followed by its other fields as `name=value`.
#[derive(Default)]
struct MessageText(String);

impl Visit for MessageText {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let separator = if self.0.is_empty() { "" } else { " " };
        if field.name() == "message" {
            let _ = write!(self.0, "{separator}{value:?}");
        } else {
            let _ = write!(self.0, "{separator}{}={value:?}", field.name());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env::VarError;

    #[test]
    fn unset_and_empty_use_the_default_silently() {
        assert!(filter_from(Err(VarError::NotPresent)).1.is_none());
        assert!(filter_from(Ok("  ".to_owned())).1.is_none());
    }

    #[test]
    fn a_valid_filter_is_accepted() {
        assert!(
            filter_from(Ok("oxyaml_server=debug,warn".to_owned()))
                .1
                .is_none()
        );
    }

    #[test]
    fn an_invalid_filter_falls_back_and_says_so() {
        let problem = filter_from(Ok("oxyaml=banana".to_owned()))
            .1
            .expect("a problem");
        assert!(problem.contains("OXYAML_LOG='oxyaml=banana'"), "{problem}");
        assert!(problem.contains("'warn'"), "{problem}");
    }
}
