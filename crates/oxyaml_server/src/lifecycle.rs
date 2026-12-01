//! The lifecycle state machine: initialize, serve, shutdown, exit.
//!
//! `lsp-server`'s helpers (`initialize`, `handle_shutdown`) do not fit: they fail on any message
//! that is not the one they expect and block in `shutdown`. This module reads the messages itself
//! so that the semantics equal yls (vscode-languageserver): requests before `initialize` get
//! `ServerNotInitialized`, requests after `shutdown` get `InvalidRequest`, `exit` ends the process
//! with 0 after `shutdown` and 1 without it.

use gen_lsp_types::{InitializeParams, LspNotificationMethod, LspRequestMethod};
use lsp_server::{Connection, ErrorCode, Message, Request, Response};

use crate::capabilities::{PositionEncoding, initialize_result};
use crate::error::ServerError;

/// How the server stopped; the binary turns it into the process exit code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitStatus {
    /// `exit` arrived after `shutdown`.
    Clean,
    /// `exit` arrived without `shutdown`, or the client went away.
    Unclean,
}

impl ExitStatus {
    /// The process exit code the LSP specification asks for.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Clean => 0,
            Self::Unclean => 1,
        }
    }
}

/// Serves LSP over stdin/stdout until the client ends the session.
///
/// # Errors
/// Returns an error when a transport thread fails.
pub fn serve_stdio() -> Result<ExitStatus, ServerError> {
    let (connection, io_threads) = Connection::stdio();
    let status = serve(&connection);
    // The writer thread ends when the connection's sender is dropped.
    drop(connection);
    io_threads.join()?;
    Ok(status)
}

/// Serves one client connection until it ends the session.
#[must_use]
pub fn serve(connection: &Connection) -> ExitStatus {
    let Some(_session) = initialize(connection) else {
        return ExitStatus::Unclean;
    };
    let mut phase = Phase::Running;
    loop {
        let Ok(message) = connection.receiver.recv() else {
            return phase.exit_status();
        };
        match message {
            Message::Request(request) => {
                let response = handle_request(&mut phase, request);
                if connection.sender.send(response.into()).is_err() {
                    return phase.exit_status();
                }
            }
            Message::Notification(notification) => {
                if LspNotificationMethod::from(notification.method.as_str())
                    == LspNotificationMethod::Exit
                {
                    return phase.exit_status();
                }
                // `initialized` starts the settings pull in task 5.3; every other notification
                // belongs to features that are not built yet, and the protocol lets a server drop them.
            }
            // Answers to server-to-client requests (settings pull, from task 5.3) land here.
            Message::Response(_) => {}
        }
    }
}

/// What the client negotiated at `initialize`; later tasks keep their session state here.
#[derive(Debug)]
struct Session {
    /// Used by document sync (task 5.4).
    #[expect(dead_code, reason = "read by document sync in task 5.4")]
    position_encoding: PositionEncoding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Running,
    ShuttingDown,
}

impl Phase {
    const fn exit_status(self) -> ExitStatus {
        match self {
            Self::Running => ExitStatus::Unclean,
            Self::ShuttingDown => ExitStatus::Clean,
        }
    }
}

/// Waits for `initialize` and answers it. `None` when the client leaves first.
fn initialize(connection: &Connection) -> Option<Session> {
    loop {
        match connection.receiver.recv().ok()? {
            Message::Request(request) => {
                let initializing =
                    LspRequestMethod::from(request.method.as_str()) == LspRequestMethod::Initialize;
                if !initializing {
                    let response = Response::new_err(
                        request.id,
                        ErrorCode::ServerNotInitialized as i32,
                        "Server not initialized.".to_owned(),
                    );
                    connection.sender.send(response.into()).ok()?;
                    continue;
                }
                let params = match serde_json::from_value::<InitializeParams>(request.params) {
                    Ok(params) => params,
                    Err(error) => {
                        let response = Response::new_err(
                            request.id,
                            ErrorCode::InvalidParams as i32,
                            format!("Invalid initialize params: {error}"),
                        );
                        connection.sender.send(response.into()).ok()?;
                        continue;
                    }
                };
                let (result, position_encoding) = initialize_result(&params.capabilities);
                connection
                    .sender
                    .send(Response::new_ok(request.id, result).into())
                    .ok()?;
                return Some(Session { position_encoding });
            }
            Message::Notification(notification) => {
                if LspNotificationMethod::from(notification.method.as_str())
                    == LspNotificationMethod::Exit
                {
                    return None;
                }
            }
            Message::Response(_) => {}
        }
    }
}

fn handle_request(phase: &mut Phase, request: Request) -> Response {
    if *phase == Phase::ShuttingDown {
        return Response::new_err(
            request.id,
            ErrorCode::InvalidRequest as i32,
            "Server is shutting down.".to_owned(),
        );
    }
    match LspRequestMethod::from(request.method.as_str()) {
        LspRequestMethod::Shutdown => {
            *phase = Phase::ShuttingDown;
            Response::new_ok(request.id, ())
        }
        LspRequestMethod::Initialize => Response::new_err(
            request.id,
            ErrorCode::InvalidRequest as i32,
            "Server is already initialized.".to_owned(),
        ),
        _ => Response::new_err(
            request.id,
            ErrorCode::MethodNotFound as i32,
            format!("Unhandled method {}", request.method),
        ),
    }
}
