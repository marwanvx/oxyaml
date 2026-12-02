//! The yls schema selection and modification protocol (`schemaSelectionHandlers.js`, `requestHandlers.js`).

use gen_lsp_types::Uri;
use lsp_server::ErrorCode;
use oxyaml_settings::Settings;
use oxyaml_syntax::ParseOptions;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::ide_bridge::version;
use crate::outgoing::notify;
use crate::routes::HandlerResult;
use crate::scheduler::error;
use crate::session::{Session, Snapshot};

/// `getSchemas`: schema descriptions associated with every YAML document of the open file.
#[allow(clippy::needless_pass_by_value)]
pub(crate) fn get_schema(
    snapshot: &Snapshot,
    token: &crate::cancel::CancelToken,
    params: Value,
) -> HandlerResult {
    let uri = schema_selection_uri(&params)?;
    let Some(document) = snapshot.documents.get(&uri) else {
        return Ok(json!([]));
    };
    if token.is_cancelled() {
        return Ok(json!([]));
    }
    let file = document.parsed(&parse_options(&snapshot.settings));
    Ok(Value::Array(snapshot.schemas.schemas_for_file(&uri, &file)))
}

/// `getAllSchemas`: applied schemas first, followed by every registered schema.
#[allow(clippy::needless_pass_by_value)]
pub(crate) fn get_all_schemas(
    snapshot: &Snapshot,
    token: &crate::cancel::CancelToken,
    params: Value,
) -> HandlerResult {
    let uri = schema_selection_uri(&params)?;
    if token.is_cancelled() {
        return Ok(json!([]));
    }
    let schemas = snapshot.documents.get(&uri).map(|document| {
        let file = document.parsed(&parse_options(&snapshot.settings));
        snapshot.schemas.all_schemas_for_file(&uri, &file)
    });
    Ok(Value::Array(schemas.unwrap_or_else(|| {
        snapshot.schemas.all_registered_schemas()
    })))
}

/// `schemaSelectionRequestHandler`: a settings application acknowledges schema-selection support.
pub(crate) fn support_schema_selection(session: &mut Session, _params: &Value) {
    session.schema_selection_supported = true;
}

/// `setConfiguration`: notify after the schema settings are installed.
pub(crate) fn settings_applied(session: &mut Session) {
    if session.schema_selection_supported {
        notify(
            &session.outgoing.sender(),
            "yaml/schema/store/initialized",
            json!({}),
        );
    }
}

pub(crate) fn positional_param(params: &Value) -> &Value {
    match params.as_array().map(Vec::as_slice) {
        Some([value]) => value,
        _ => params,
    }
}

fn schema_selection_uri(params: &Value) -> Result<Uri, lsp_server::ResponseError> {
    Uri::deserialize(positional_param(params))
        .map_err(|cause| error(ErrorCode::InvalidParams, &cause.to_string()))
}

fn parse_options(settings: &Settings) -> ParseOptions {
    ParseOptions::from_settings(version(settings.yaml_version), &settings.custom_tags)
}

/// `MODIFICATION_ACTIONS` (`yamlSchemaService.js`).
#[derive(Clone, Copy)]
pub(crate) enum SchemaAction {
    Delete,
    Add,
    DeleteAll,
}

impl SchemaAction {
    pub(crate) fn parse(value: &Value) -> Option<Self> {
        match (value.as_i64(), value.as_str()) {
            (Some(0), _) | (_, Some("delete")) => Some(Self::Delete),
            (Some(1), _) | (_, Some("add")) => Some(Self::Add),
            (Some(2), _) | (_, Some("deleteAll")) => Some(Self::DeleteAll),
            _ => None,
        }
    }
}

/// `registerSchemaModificationNotificationHandler`: apply a schema edit and invalidate its resolved cache.
#[allow(
    clippy::needless_pass_by_value,
    clippy::unnecessary_wraps,
    reason = "the signature is fixed by the BackgroundRequest handler type"
)]
pub(crate) fn modify_schema(
    snapshot: &Snapshot,
    _token: &crate::cancel::CancelToken,
    params: Value,
) -> HandlerResult {
    snapshot.schemas.modify_schema(&params);
    Ok(Value::Null)
}
