//! Language Server Protocol front end: event loop, local and background tasks, panic isolation, document state, settings intake, yaml-language-server custom requests.
//!
//! [`lifecycle`] owns initialize, shutdown and exit and reads every message; everything else goes
//! to the [`scheduler`], which runs handlers (found by `routes`) locally or on the pool.
//! Settings intake and document sync are handlers in the same table.

mod cancel;
mod capabilities;
mod code_actions;
mod code_lens;
mod commands;
mod completion;
mod diagnostics;
mod document_sync;
mod documents;
mod error;
mod formatting;
mod hover;
mod ide_bridge;
mod lifecycle;
mod limit_warnings;
mod logging;
mod navigation;
mod on_type;
mod outgoing;
mod routes;
mod scheduler;
mod schema_protocol;
mod schemas;
mod session;
mod settings_intake;
mod structure;
#[cfg(feature = "test-requests")]
mod test_requests;

pub use capabilities::{PositionEncoding, initialize_result};
pub use diagnostics::{BatchDiagnostics, diagnostic_json};
pub use error::ServerError;
pub use lifecycle::{ExitStatus, serve, serve_stdio};
pub use logging::ClientLog;
pub use scheduler::WORKER_STACK;
