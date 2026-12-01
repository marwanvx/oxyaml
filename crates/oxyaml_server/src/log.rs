//! The single place the server writes its own log lines. Task 5.5 replaces the body with
//! `tracing` (stderr and `window/logMessage`); callers stay as they are.

pub(crate) fn error(message: &str) {
    eprintln!("oxyaml: error: {message}");
}
