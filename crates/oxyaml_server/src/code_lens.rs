//! `textDocument/codeLens`, `codeLens/resolve`, and `workspace/executeCommand`
//! (`languageserver/handlers/languageHandlers.ts`, `workspaceHandlers.ts`, `services/yamlCommands.ts`).

use gen_lsp_types::{CodeLens as LspCodeLens, LspRequestMethod};
use lsp_server::ErrorCode;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::cancel::CancelToken;
use crate::ide_bridge::{
    cancelled_error, command_json, ide_document, parsed_for_ide, range_json,
    resolve_document_schema,
};
use crate::routes::HandlerResult;
use crate::scheduler::error;
use crate::session::Snapshot;
use crate::structure::{DocumentParams, invalid};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExecuteCommandParams {
    command: String,
    #[serde(default)]
    arguments: Option<Vec<Value>>,
}

#[derive(Deserialize)]
struct WorkspaceFolderUri {
    uri: String,
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "the signature is fixed by the BackgroundRequest handler type"
)]
pub(crate) fn code_lens(snapshot: &Snapshot, token: &CancelToken, params: Value) -> HandlerResult {
    let params = DocumentParams::deserialize(params).map_err(|cause| invalid(&cause))?;
    let uri = params.text_document.uri;
    let Some(document) = snapshot.documents.get(&uri) else {
        return Ok(Value::Null);
    };
    if token.is_cancelled() {
        return Err(cancelled_error());
    }
    let file = parsed_for_ide(snapshot, document);
    let ide = ide_document(document, snapshot.position_encoding.column_unit());
    let Some(lenses) =
        oxyaml_ide::code_lens::code_lens(&file, ide, &|| token.is_cancelled(), |doc_index| {
            resolve_document_schema(snapshot, &uri, &file, doc_index)
        })
    else {
        return Err(cancelled_error());
    };
    Ok(Value::Array(
        lenses
            .iter()
            .map(|lens| {
                json!({
                    "range": range_json(lens.range),
                    "command": command_json(&lens.command),
                })
            })
            .collect(),
    ))
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "the signature is fixed by the BackgroundRequest handler type"
)]
pub(crate) fn code_lens_resolve(
    _snapshot: &Snapshot,
    _token: &CancelToken,
    params: Value,
) -> HandlerResult {
    LspCodeLens::deserialize(&params).map_err(|cause| invalid(&cause))?;
    Ok(params)
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "the signature is fixed by the BackgroundRequest handler type"
)]
pub(crate) fn execute_command(
    snapshot: &Snapshot,
    token: &CancelToken,
    params: Value,
) -> HandlerResult {
    let params = ExecuteCommandParams::deserialize(params).map_err(|cause| invalid(&cause))?;
    if params.command != oxyaml_ide::commands::JUMP_TO_SCHEMA {
        return Err(error(
            ErrorCode::InternalError,
            &oxyaml_ide::messages::request_failed(
                LspRequestMethod::WorkspaceExecuteCommand.as_str(),
                &format!("Command '{}' not found", params.command),
            ),
        ));
    }
    let Some(raw_uri) = params
        .arguments
        .as_deref()
        .and_then(|args| args.first())
        .and_then(Value::as_str)
        .filter(|uri| !uri.is_empty())
    else {
        return Ok(Value::Null);
    };
    if token.is_cancelled() {
        return Err(cancelled_error());
    }

    let folders_value = snapshot
        .client
        .request_json(
            LspRequestMethod::WorkspaceWorkspaceFolders.as_str(),
            Value::Null,
        )
        .map_err(|message| error(ErrorCode::InternalError, &message))?;
    let folders: Vec<WorkspaceFolderUri> = if folders_value.is_null() {
        Vec::new()
    } else {
        Vec::<WorkspaceFolderUri>::deserialize(folders_value).map_err(|cause| invalid(&cause))?
    };
    let folder_uris: Vec<&str> = folders.iter().map(|folder| folder.uri.as_str()).collect();
    let target_uri = oxyaml_ide::commands::jump_to_schema_target_uri(raw_uri, &folder_uris);

    if token.is_cancelled() {
        return Err(cancelled_error());
    }
    let show_result = snapshot
        .client
        .request_json(
            LspRequestMethod::WindowShowDocument.as_str(),
            json!({
                "uri": target_uri,
                "external": false,
                "takeFocus": true,
            }),
        )
        .map_err(|message| error(ErrorCode::InternalError, &message))?;

    if show_result.is_null() || show_result == Value::Bool(false) {
        snapshot.client.fire_request(
            LspRequestMethod::WindowShowMessageRequest.as_str(),
            json!({
                "type": 1,
                "message": format!("Cannot open {target_uri}"),
                "actions": [],
            }),
        );
    }

    Ok(Value::Null)
}
