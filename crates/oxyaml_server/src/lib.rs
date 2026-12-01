//! Language Server Protocol front end: event loop, local and background tasks, panic isolation, document state, settings intake, yaml-language-server custom requests.
//!
//! Today: the lifecycle (initialize, shutdown, exit) and capability negotiation. The scheduler,
//! settings and document sync plug into [`lifecycle`]'s main loop in later M0 tasks.

mod capabilities;
mod error;
mod lifecycle;

pub use capabilities::{PositionEncoding, initialize_result};
pub use error::ServerError;
pub use lifecycle::{ExitStatus, serve, serve_stdio};
