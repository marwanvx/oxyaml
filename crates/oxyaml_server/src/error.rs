use thiserror::Error;

/// Why the server could not run to the end of its lifecycle.
#[derive(Debug, Error)]
pub enum ServerError {
    /// Reading from or writing to the client failed.
    #[error("transport error: {0}")]
    Transport(#[from] std::io::Error),
    /// A transport thread panicked.
    #[error("a transport thread panicked")]
    TransportPanic,
}
