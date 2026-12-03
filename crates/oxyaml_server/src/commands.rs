//! `workspace/executeCommand` and `jumpToSchema`
//! (`languageserver/handlers/workspaceHandlers.ts`, `languageserver/commandExecutor.ts`, `services/yamlCommands.ts`).

use gen_lsp_types::LspRequestMethod;
use lsp_server::ErrorCode;
use oxyaml_ide::commands::{JUMP_TO_SCHEMA, jump_to_schema_target_uri};
use oxyaml_ide::messages::request_failed;
use serde_json::{Value, json};

use crate::cancel::CancelToken;
use crate::ide_bridge::cancelled_error;
use crate::routes::HandlerResult;
use crate::scheduler::error;
use crate::session::Snapshot;

/// `executeCommand` in yls `languageserver/commandExecutor.ts`.
#[allow(
    clippy::needless_pass_by_value,
    reason = "the signature is fixed by the BackgroundRequest handler type"
)]
pub(crate) fn execute_command(
    snapshot: &Snapshot,
    token: &CancelToken,
    params: Value,
) -> HandlerResult {
    let failed = |message: &str| {
        error(
            ErrorCode::InternalError,
            &request_failed(LspRequestMethod::WorkspaceExecuteCommand.as_str(), message),
        )
    };
    let command = params["command"].as_str().unwrap_or("undefined");
    if command != JUMP_TO_SCHEMA {
        return Err(failed(&format!("Command '{command}' not found")));
    }
    let Some(arguments) = params["arguments"].as_array() else {
        return Err(failed(
            "Spread syntax requires ...iterable[Symbol.iterator] to be a function",
        ));
    };
    let Some(uri) = arguments
        .first()
        .and_then(Value::as_str)
        .filter(|uri| !uri.is_empty())
    else {
        return Ok(Value::Null);
    };
    if token.is_cancelled() {
        return Err(cancelled_error());
    }
    jump_to_schema(snapshot, token, uri).map_err(|message| {
        if token.is_cancelled() {
            cancelled_error()
        } else {
            failed(&message)
        }
    })
}

/// The `jumpToSchema` callback in yls `services/yamlCommands.ts`.
fn jump_to_schema(snapshot: &Snapshot, token: &CancelToken, uri: &str) -> Result<Value, String> {
    let client = &snapshot.client;
    let folders = client.request(
        LspRequestMethod::WorkspaceWorkspaceFolders.as_str(),
        Value::Null,
    )?;
    if token.is_cancelled() {
        return Err(String::new());
    }
    let relative = !uri.contains(':') && !uri.starts_with('/');
    if folders.is_null() && (relative || uri.starts_with("file://")) {
        return Err("Cannot read properties of null (reading 'length')".to_owned());
    }
    let single_folder = folders
        .as_array()
        .filter(|items| items.len() == 1)
        .and_then(|items| items[0]["uri"].as_str());
    let folder_uris = single_folder.map(|uri| [uri]);
    let target_uri = jump_to_schema_target_uri(uri, folder_uris.as_ref().map_or(&[][..], |u| u));

    let result = client.request(
        LspRequestMethod::WindowShowDocument.as_str(),
        json!({"uri": target_uri, "external": false, "takeFocus": true}),
    )?;
    // yls tests the result object itself, so {success: false} is still truthy.
    if matches!(result, Value::Null | Value::Bool(false)) {
        client.fire_request(
            LspRequestMethod::WindowShowMessageRequest,
            json!({"type": 1, "message": format!("Cannot open {target_uri}"), "actions": []}),
        );
    }
    Ok(Value::Null)
}
