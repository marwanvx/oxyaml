//! The lifecycle state machine: initialize, serve, shutdown, exit.
//!
//! `lsp-server`'s helpers (`initialize`, `handle_shutdown`) do not fit: they fail on any message
//! that is not the one they expect and block in `shutdown`. This module reads the messages itself
//! so that the semantics equal yls (vscode-languageserver): requests before `initialize` get
//! `ServerNotInitialized`, requests after `shutdown` get `InvalidRequest`, `exit` ends the process
//! with 0 after `shutdown` and 1 without it.

use std::sync::Arc;

use gen_lsp_types::{InitializeParams, LspNotificationMethod, LspRequestMethod};
use lsp_server::{Connection, ErrorCode, Message, Response};
use oxyaml_resolver::{Folder, Workspace};

use crate::capabilities::initialize_result;
use crate::error::ServerError;
use crate::logging::{self, ClientLog};
use crate::scheduler::Scheduler;
use crate::session::{ClientSupport, Session};
use crate::settings_intake;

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
/// Returns an error when a worker or transport thread fails.
pub fn serve_stdio() -> Result<ExitStatus, ServerError> {
    let client_log = logging::init();
    let (connection, io_threads) = Connection::stdio();
    let status = serve(&connection, &client_log);
    // The writer thread ends when the connection's sender is dropped.
    drop(connection);
    io_threads.join()?;
    status
}

/// Serves one client connection until it ends the session. Log events reach the client through
/// `client_log` from the moment `initialize` is answered.
///
/// # Errors
/// Returns an error when the worker threads cannot be started.
pub fn serve(connection: &Connection, client_log: &ClientLog) -> Result<ExitStatus, ServerError> {
    let Some(mut session) = initialize(connection) else {
        return Ok(ExitStatus::Unclean);
    };
    let scheduler = Scheduler::new(connection.sender.clone())?;
    let (internal_tx, internal_rx) = crossbeam_channel::unbounded();
    session.arm_workers(scheduler.fetch_sender(), internal_tx);
    client_log.arm(connection.sender.clone());
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "oxyaml initialized");
    let mut phase = Phase::Running;
    let status = loop {
        let settings_timeout = match phase {
            Phase::Running => session.deferred_settings_deadline(),
            Phase::ShuttingDown => None,
        }
        .map_or_else(crossbeam_channel::never, crossbeam_channel::at);
        let message = crossbeam_channel::select! {
            recv(connection.receiver) -> message => {
                let Ok(message) = message else {
                    break phase.exit_status();
                };
                message
            }
            recv(internal_rx) -> event => {
                if let Ok(event) = event && phase == Phase::Running {
                    scheduler.internal(&mut session, event);
                }
                continue;
            }
            recv(settings_timeout) -> _ => {
                scheduler.flush_deferred(&mut session);
                continue;
            }
        };
        match message {
            Message::Request(request) => match phase {
                Phase::ShuttingDown => {
                    let response = Response::new_err(
                        request.id,
                        ErrorCode::InvalidRequest as i32,
                        "Server is shutting down.".to_owned(),
                    );
                    if connection.sender.send(response.into()).is_err() {
                        break phase.exit_status();
                    }
                }
                Phase::Running => match LspRequestMethod::from(request.method.as_str()) {
                    LspRequestMethod::Shutdown => {
                        phase = Phase::ShuttingDown;
                        let response = Response::new_ok(request.id, ());
                        if connection.sender.send(response.into()).is_err() {
                            break phase.exit_status();
                        }
                    }
                    LspRequestMethod::Initialize => {
                        let response = Response::new_err(
                            request.id,
                            ErrorCode::InvalidRequest as i32,
                            "Server is already initialized.".to_owned(),
                        );
                        if connection.sender.send(response.into()).is_err() {
                            break phase.exit_status();
                        }
                    }
                    _ => scheduler.request(&mut session, request),
                },
            },
            Message::Notification(notification) => {
                if LspNotificationMethod::from(notification.method.as_str())
                    == LspNotificationMethod::Exit
                {
                    break phase.exit_status();
                }
                scheduler.notification(&mut session, notification);
            }
            Message::Response(response) => scheduler.response(&mut session, response),
        }
    };
    // Workers waiting for the client's answer to a `vscode/content` request must not delay the exit.
    session.outgoing.content().close();
    scheduler.stop();
    // The writer thread only ends once every sender is gone, this one included.
    client_log.disarm();
    tracing::debug!(?status, "server stopped");
    Ok(status)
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
                let workspace = workspace_of(&request.params);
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
                let mut session = Session::new(
                    position_encoding,
                    ClientSupport::from_capabilities(&params.capabilities),
                    connection.sender.clone(),
                );
                session.workspace = workspace;
                if let Some(options) = &params.initialization_options {
                    settings_intake::apply_initialization_options(
                        Arc::make_mut(&mut session.settings),
                        options,
                    );
                }
                session.refresh_schemas(false);
                return Some(session);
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

/// `yamlSettings.workspaceRoot` (`rootUri`) and `workspaceFolders` of the `initialize` params.
fn workspace_of(params: &serde_json::Value) -> Workspace {
    Workspace::new(
        params["rootUri"].as_str(),
        folders_of(&params["workspaceFolders"]),
    )
}

/// A JSON array of `WorkspaceFolder`s.
pub(crate) fn folders_of(folders: &serde_json::Value) -> Vec<Folder> {
    folders
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|folder| {
            Some(Folder {
                name: folder["name"].as_str()?.to_owned(),
                uri: folder["uri"].as_str()?.to_owned(),
            })
        })
        .collect()
}
