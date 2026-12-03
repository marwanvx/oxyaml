use gen_lsp_types::LspRequestMethod;
use lsp_server::ErrorCode;
use oxyaml_ide::code_actions::{CodeActionOptions, get_code_action};
use oxyaml_ide::messages;
use serde::Deserialize;
use serde_json::Value;

use crate::cancel::CancelToken;
use crate::ide_bridge::{ide_document, parsed_for_ide};
use crate::routes::HandlerResult;
use crate::scheduler::error;
use crate::session::Snapshot;
use crate::structure::{Identifier, invalid};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CodeActionParams {
    text_document: Identifier,
    #[serde(default)]
    range: Value,
    #[serde(default)]
    context: Value,
}

/// `codeActionHandler` in yls `languageserver/handlers/languageHandlers.ts`.
pub(crate) fn code_action_handler(
    snapshot: &Snapshot,
    _token: &CancelToken,
    params: Value,
) -> HandlerResult {
    let mut params = CodeActionParams::deserialize(params).map_err(|cause| invalid(&cause))?;
    let uri = params.text_document.uri;
    let Some(document) = snapshot.documents.get(&uri) else {
        return Ok(Value::Null);
    };
    let parsed = document
        .validated_wrapped()
        .filter(|_| snapshot.settings.custom_tags.is_empty())
        .unwrap_or_else(|| parsed_for_ide(snapshot, document));
    let ide = ide_document(document, snapshot.position_encoding.column_unit());
    let mut indentation = snapshot.settings.indentation.as_deref();
    if !snapshot.action_settings_configured {
        indentation = indentation.or(Some("  "));
    }
    get_code_action(
        ide,
        &parsed,
        uri.as_str(),
        &params.range,
        params
            .context
            .get_mut("diagnostics")
            .map_or(Value::Null, Value::take),
        CodeActionOptions {
            indentation,
            line_width: snapshot.settings.format.print_width as usize,
            show_document: snapshot.show_document,
        },
        &document.code_actions,
    )
    .map_err(|message| {
        error(
            ErrorCode::InternalError,
            &messages::request_failed(LspRequestMethod::TextDocumentCodeAction.as_str(), message),
        )
    })
}
