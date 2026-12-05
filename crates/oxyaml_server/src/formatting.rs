use gen_lsp_types::{
    ConfigurationItem, ConfigurationParams, LspRequestMethod, Registration, RegistrationParams,
    Unregistration, UnregistrationParams,
};
use oxyaml_ide::doc_text::Range;
use oxyaml_ide::formatting::{self, FormatOptions, ProseWrap, TrailingComma};
use oxyaml_settings::FormatSettings;
use oxyaml_syntax::{LineCol, TextSize};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::cancel::CancelToken;
use crate::documents::Document;
use crate::ide_bridge::range_json;
use crate::outgoing::{Outgoing, Purpose};
use crate::routes::HandlerResult;
use crate::session::Snapshot;
use crate::structure::{Identifier, invalid};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FormattingParams {
    text_document: Identifier,
    options: RequestOptions,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RequestOptions {
    tab_size: Option<u32>,
    tab_width: Option<u32>,
}

/// `formatterHandler` from yls's `languageserver/handlers/languageHandlers.ts`.
pub(crate) fn formatter_handler(
    snapshot: &Snapshot,
    _token: &CancelToken,
    params: Value,
) -> HandlerResult {
    let params = FormattingParams::deserialize(params).map_err(|error| invalid(&error))?;
    let uri = &params.text_document.uri;
    let Some(document) = snapshot.documents.get(uri) else {
        return Ok(json!([]));
    };
    let (scoped, language) = resolve_formatter_settings(snapshot, uri, document);
    let fallback = &snapshot.settings.format;
    let enabled = language
        .get("yaml.format.enable")
        .and_then(Value::as_bool)
        .or_else(|| scoped.get("enable").and_then(Value::as_bool))
        .unwrap_or(fallback.enable);
    if !enabled {
        return Ok(json!([]));
    }
    Ok(format(snapshot, document, fallback, &scoped, &params.options).unwrap_or_else(|| json!([])))
}

/// `resolveFormatterSettings` from yls's `languageserver/handlers/languageHandlers.ts`.
fn resolve_formatter_settings(
    snapshot: &Snapshot,
    uri: &gen_lsp_types::Uri,
    document: &Document,
) -> (Value, Value) {
    if !snapshot.configuration {
        return (Value::Null, Value::Null);
    }

    let items = [
        "yaml.format".to_owned(),
        format!("[{}]", document.language_id()),
    ]
    .into_iter()
    .map(|section| ConfigurationItem {
        scope_uri: Some(uri.clone()),
        section: Some(section),
    })
    .collect();
    let result = snapshot.client.request(
        LspRequestMethod::WorkspaceConfiguration.as_str(),
        json!(ConfigurationParams { items }),
    );
    let Ok(Value::Array(settings)) = result else {
        return (Value::Null, Value::Null);
    };
    let mut settings = settings.into_iter();
    (
        settings.next().unwrap_or_default(),
        settings.next().unwrap_or_default(),
    )
}

/// `YAMLFormatter.format` from yls's `languageservice/services/yamlFormatter.ts`.
fn format(
    snapshot: &Snapshot,
    document: &Document,
    fallback: &FormatSettings,
    scoped: &Value,
    request: &RequestOptions,
) -> Option<Value> {
    // The language override can veto formatting, but cannot turn on the configured formatter.
    if !fallback.enable {
        return None;
    }

    let defaults = FormatOptions::default();
    let tab_width = match scoped.get("tabWidth") {
        Some(width) => {
            let width = match width {
                Value::Null | Value::Bool(false) => scoped.get("tabSize"),
                Value::Number(number) if number.as_f64() == Some(0.0) => scoped.get("tabSize"),
                Value::String(text) if text.is_empty() => scoped.get("tabSize"),
                _ => Some(width),
            };
            match width {
                None | Some(Value::Null) => defaults.tab_width,
                Some(width) => usize::try_from(width.as_u64()?).ok()?,
            }
        }
        None => request
            .tab_width
            .filter(|&width| width != 0)
            .or(request.tab_size.filter(|&width| width != 0))
            .map_or(defaults.tab_width, |width| width as usize),
    };
    let print_width = match scoped.get("printWidth") {
        None => fallback.print_width as usize,
        Some(Value::Null) => defaults.print_width,
        Some(width) => usize::try_from(width.as_u64()?).ok()?,
    };
    let single_quote = match scoped.get("singleQuote") {
        None => fallback.single_quote,
        Some(Value::Null) => defaults.single_quote,
        Some(flag) => flag.as_bool()?,
    };
    let preserve_quotes = match scoped.get("preserveQuotes") {
        None => fallback.preserve_quotes,
        Some(value) => value.as_bool().unwrap_or(defaults.preserve_quotes),
    };
    let bracket_spacing = match scoped.get("bracketSpacing") {
        None => fallback.bracket_spacing,
        Some(Value::Null) => defaults.bracket_spacing,
        Some(flag) => flag.as_bool()?,
    };
    let prose_wrap = match scoped.get("proseWrap") {
        None => fallback.prose_wrap,
        Some(Value::String(wrap)) if wrap == "always" => ProseWrap::Always,
        Some(Value::String(wrap)) if wrap == "never" => ProseWrap::Never,
        _ => ProseWrap::Preserve,
    };
    let trailing_comma = match scoped.get("trailingComma") {
        None => fallback.trailing_comma,
        Some(value) => value.as_bool() != Some(false),
    };
    let options = FormatOptions {
        tab_width,
        print_width,
        single_quote,
        preserve_quotes,
        bracket_spacing,
        prose_wrap,
        trailing_comma: if trailing_comma {
            TrailingComma::All
        } else {
            TrailingComma::None
        },
    };

    let text = document.text();
    let formatted = formatting::format(text, &options).ok()?;
    if formatted == text {
        return None;
    }
    let end = document.line_index().line_col(
        text,
        TextSize::try_from(text.len()).unwrap_or(TextSize::new(u32::MAX)),
        snapshot.position_encoding.column_unit(),
    );
    let range = Range {
        start: LineCol { line: 0, col: 0 },
        end,
    };
    Some(json!([{"range": range_json(range), "newText": formatted}]))
}

/// The disposable formatter registration from yls's `languageserver/handlers/settingsHandlers.ts`.
#[derive(Debug, Default)]
pub(crate) struct FormatterRegistration {
    next_id: u64,
    active: Option<(u64, bool)>,
}

impl FormatterRegistration {
    /// The dynamic enable/disable branch of `setConfiguration` in yls's `languageserver/handlers/settingsHandlers.ts`.
    pub(crate) fn update(&mut self, outgoing: &mut Outgoing, yaml: &Value) {
        let method = LspRequestMethod::TextDocumentFormatting.as_str();
        // Registration uses the latest pull, even when it leaves the previous formatter settings in force.
        if yaml["format"]["enable"].as_bool() == Some(true) {
            if self.active.is_none() {
                let id = self.next_id;
                self.next_id += 1;
                self.active = Some((id, false));
                outgoing.send(
                    Purpose::RegisterFormatting(id),
                    LspRequestMethod::ClientRegisterCapability,
                    RegistrationParams {
                        registrations: vec![Registration {
                            id: format!("oxyaml-formatting-{id}"),
                            method: method.to_owned(),
                            register_options: Some(json!({
                                "documentSelector": [
                                    {"language": "yaml"},
                                    {"language": "yaml-textmate"},
                                    {"language": "yaml-tmlanguage"},
                                    {"language": "ansible"},
                                    {"language": "azure-pipelines"},
                                    {"language": "dockercompose"},
                                    {"language": "github-actions-workflow"},
                                    {"language": "home-assistant"},
                                    {"language": "manifest-yaml"},
                                    {"language": "spring-boot-properties-yaml"}
                                ]
                            })),
                        }],
                    },
                );
            }
        } else if let Some((id, true)) = self.active.take() {
            unregister(outgoing, id);
        }
    }

    /// The disposal promise of `setConfiguration` in yls's `languageserver/handlers/settingsHandlers.ts`.
    pub(crate) fn registered(&mut self, outgoing: &mut Outgoing, id: u64) {
        if let Some((active, acknowledged)) = &mut self.active
            && *active == id
        {
            *acknowledged = true;
        } else {
            unregister(outgoing, id);
        }
    }
}

/// Disposes the registration created in yls's `languageserver/handlers/settingsHandlers.ts`.
fn unregister(outgoing: &mut Outgoing, id: u64) {
    outgoing.send(
        Purpose::Register,
        LspRequestMethod::ClientUnregisterCapability,
        UnregistrationParams::new(vec![Unregistration {
            id: format!("oxyaml-formatting-{id}"),
            method: LspRequestMethod::TextDocumentFormatting.as_str().to_owned(),
        }]),
    );
}
