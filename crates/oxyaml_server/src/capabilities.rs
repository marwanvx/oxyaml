//! Capability negotiation: the one place that decides what the server advertises.

use gen_lsp_types::{
    ClientCapabilities, CodeLensOptions, CompletionOptions, DocumentLinkOptions,
    DocumentOnTypeFormattingOptions, ExecuteCommandOptions, InitializeResult, PositionEncodingKind,
    RenameOptions, ServerCapabilities, ServerInfo, TextDocumentSyncKind,
};
use oxyaml_syntax::ColumnUnit;

/// How a client counts the `character` of a position (LSP 3.17 position encodings).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionEncoding {
    /// UTF-16 code units: the LSP default, always supported.
    Utf16,
    /// UTF-8 bytes: selected only when the client offers it.
    Utf8,
}

impl PositionEncoding {
    /// Picks UTF-8 when the client offers it in `general.positionEncodings`, else UTF-16
    /// (docs/DIFFERENCES.md entry 1).
    #[must_use]
    pub fn negotiate(client: &ClientCapabilities) -> Self {
        let offers_utf8 = client
            .general
            .as_ref()
            .and_then(|general| general.position_encodings.as_ref())
            .is_some_and(|offered| offered.contains(&PositionEncodingKind::UTF8));
        if offers_utf8 { Self::Utf8 } else { Self::Utf16 }
    }

    /// What one `character` of a position counts.
    pub(crate) const fn column_unit(self) -> ColumnUnit {
        match self {
            Self::Utf16 => ColumnUnit::Utf16,
            Self::Utf8 => ColumnUnit::Utf8,
        }
    }

    /// The value for `ServerCapabilities.positionEncoding`. UTF-16 is left out because it is the
    /// default and yls never sends the field, so the result stays equal to the oracle's.
    fn advertised(self) -> Option<PositionEncodingKind> {
        match self {
            Self::Utf16 => None,
            Self::Utf8 => Some(PositionEncodingKind::UTF8),
        }
    }
}

/// The capabilities of this build (docs/DIFFERENCES.md entry 4: never advertise what is not
/// implemented). Each milestone adds its providers here, with the option shape yls uses, until the
/// set equals yls's at M4.
///
/// M0 advertises text synchronisation only. yls sends the bare kind `2` (incremental), so we do
/// too. Not yet advertised although yls does: every feature provider (M1 onwards).
fn server_capabilities(
    encoding: PositionEncoding,
    pull_diagnostics: bool,
    formatting_registers: bool,
) -> ServerCapabilities {
    ServerCapabilities {
        position_encoding: encoding.advertised(),
        // Pull model only for a client that supports it (docs/DIFFERENCES.md entry 2); yls has none.
        diagnostic_provider: pull_diagnostics
            .then(|| {
                serde_json::from_value(serde_json::json!({
                    "interFileDependencies": false,
                    "workspaceDiagnostics": false
                }))
                .ok()
            })
            .flatten(),
        text_document_sync: Some(TextDocumentSyncKind::Incremental.into()),
        completion_provider: Some(CompletionOptions {
            resolve_provider: Some(false),
            ..CompletionOptions::default()
        }),
        // yls always advertises folder support, whatever the client sent
        workspace: serde_json::from_value(serde_json::json!({
            "workspaceFolders": {"changeNotifications": true, "supported": true}
        }))
        .ok(),
        hover_provider: Some(true.into()),
        document_symbol_provider: Some(true.into()),
        definition_provider: Some(true.into()),
        rename_provider: Some(
            RenameOptions {
                prepare_provider: Some(true),
                ..RenameOptions::default()
            }
            .into(),
        ),
        document_link_provider: Some(DocumentLinkOptions::default()),
        document_formatting_provider: Some((!formatting_registers).into()),
        document_on_type_formatting_provider: Some(DocumentOnTypeFormattingOptions::new(
            "\n".to_owned(),
            None,
        )),
        folding_range_provider: Some(true.into()),
        selection_range_provider: Some(true.into()),
        code_action_provider: Some(true.into()),
        code_lens_provider: Some(CodeLensOptions {
            resolve_provider: Some(false),
            ..CodeLensOptions::default()
        }),
        execute_command_provider: Some(ExecuteCommandOptions {
            commands: oxyaml_ide::commands::COMMANDS
                .iter()
                .map(|command| (*command).to_owned())
                .collect(),
            ..ExecuteCommandOptions::default()
        }),
        ..ServerCapabilities::default()
    }
}

/// The `initialize` answer for a client, and the position encoding it selects.
#[must_use]
pub fn initialize_result(client: &ClientCapabilities) -> (InitializeResult, PositionEncoding) {
    let encoding = PositionEncoding::negotiate(client);
    let result = InitializeResult {
        capabilities: server_capabilities(
            encoding,
            client
                .text_document
                .as_ref()
                .is_some_and(|text_document| text_document.diagnostic.is_some()),
            formatting_registers(client),
        ),
        server_info: Some(ServerInfo {
            name: "oxyaml".to_owned(),
            version: Some(env!("CARGO_PKG_VERSION").to_owned()),
        }),
    };
    (result, encoding)
}

/// `clientDynamicRegisterSupport` from yls's `yamlServerInit.ts`.
pub(crate) fn formatting_registers(client: &ClientCapabilities) -> bool {
    client
        .text_document
        .as_ref()
        .and_then(|document| document.formatting.as_ref())
        .and_then(|formatting| formatting.dynamic_registration)
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gen_lsp_types::GeneralClientCapabilities;

    fn offering(encodings: Vec<PositionEncodingKind>) -> ClientCapabilities {
        ClientCapabilities {
            general: Some(GeneralClientCapabilities {
                position_encodings: Some(encodings),
                ..GeneralClientCapabilities::default()
            }),
            ..ClientCapabilities::default()
        }
    }

    #[test]
    fn utf8_is_selected_when_offered() {
        let client = offering(vec![
            PositionEncodingKind::UTF16,
            PositionEncodingKind::UTF8,
        ]);
        assert_eq!(PositionEncoding::negotiate(&client), PositionEncoding::Utf8);
    }

    #[test]
    fn utf16_is_the_default_without_an_offer() {
        let client = ClientCapabilities::default();
        assert_eq!(
            PositionEncoding::negotiate(&client),
            PositionEncoding::Utf16
        );
    }

    #[test]
    fn utf16_is_not_advertised_so_the_result_equals_yls() {
        let (result, _) = initialize_result(&offering(vec![PositionEncodingKind::UTF16]));
        assert_eq!(result.capabilities.position_encoding, None);
    }
}
