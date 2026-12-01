//! Language Server Protocol front end: event loop, local and background tasks, panic isolation, document state, settings intake, yaml-language-server custom requests.
//!
//! [`lifecycle`] owns initialize, shutdown and exit and reads every message; everything else goes
//! to the [`scheduler`], which runs handlers (found by `routes`) locally or on the pool.
//! Settings and document sync plug in as handlers in later M0 tasks.

mod cancel;
mod capabilities;
mod document_sync;
mod documents;
mod error;
mod lifecycle;
mod logging;
mod outgoing;
mod routes;
mod scheduler;
mod session;
mod settings_intake;
#[cfg(feature = "test-requests")]
mod test_requests;

pub use capabilities::{PositionEncoding, initialize_result};
pub use error::ServerError;
pub use lifecycle::{ExitStatus, serve, serve_stdio};
pub use logging::ClientLog;
