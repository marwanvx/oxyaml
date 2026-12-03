//! What the handlers share to talk to `oxyaml_ide`: the document it reads, the YAML version setting as a parser
//! version, shared cursor options and document schemas, and positions and ranges as LSP JSON.

use std::sync::Arc;

use gen_lsp_types::Uri;
use lsp_server::{ErrorCode, ResponseError};
use oxyaml_ide::commands::Command;
use oxyaml_ide::cursor::{CursorOptions, DocumentSchema};
use oxyaml_ide::doc_text::{Document as IdeDocument, Range};
use oxyaml_settings::{Settings, YamlVersion};
use oxyaml_syntax::{ColumnUnit, LineCol, ParseOptions, ParsedFile, Version};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::documents::Document;
use crate::scheduler::error;
use crate::session::Snapshot;
use crate::structure::{Identifier, Position};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TextDocumentPositionParams {
    pub(crate) text_document: Identifier,
    pub(crate) position: Position,
}

pub(crate) fn cancelled_error() -> ResponseError {
    error(ErrorCode::RequestCanceled, "Request cancelled.")
}

pub(crate) fn cursor_options<'a>(
    settings: &'a Settings,
    indentation: Option<&'a str>,
) -> CursorOptions<'a> {
    CursorOptions {
        indentation,
        yaml_version: version(settings.yaml_version),
        custom_tags: &settings.custom_tags,
    }
}

pub(crate) fn resolve_document_schema(
    snapshot: &Snapshot,
    uri: &Uri,
    file: &ParsedFile,
    doc_index: usize,
) -> Option<DocumentSchema> {
    let yaml_doc = file.documents.get(doc_index)?;
    let resolved = snapshot.schemas.resolve_document(uri, yaml_doc)?;
    Some(DocumentSchema {
        outcome: resolved.outcome,
        url: resolved.uri.as_str().to_owned(),
        uri: uri.as_str().to_owned(),
        include_errors_for_sequence: resolved.include_errors_for_sequence,
    })
}

pub(crate) fn ide_document(document: &Document, unit: ColumnUnit) -> IdeDocument<'_> {
    IdeDocument {
        text: document.text(),
        line_index: document.line_index(),
        unit,
    }
}

/// The tree yls's `yamlDocumentsCache.getYamlDocument(document)` hands to IDE features: parsed with the
/// options of the last validation unless it used custom tags, which this call's default options replace.
pub(crate) fn parsed_for_ide(snapshot: &Snapshot, document: &Document) -> Arc<ParsedFile> {
    let settings = &snapshot.settings;
    let options = if settings.custom_tags.is_empty() {
        ParseOptions::from_settings::<String>(version(settings.yaml_version), &[])
    } else {
        ParseOptions::default()
    };
    document.parsed(&options)
}

/// Neither crate depends on the other, so the mapping lives here.
pub(crate) const fn version(setting: YamlVersion) -> Version {
    match setting {
        YamlVersion::V1_1 => Version::V1_1,
        YamlVersion::V1_2 => Version::V1_2,
    }
}

pub(crate) fn position_json(at: LineCol) -> Value {
    json!({"line": at.line, "character": at.col})
}

pub(crate) fn range_json(range: Range) -> Value {
    json!({"start": position_json(range.start), "end": position_json(range.end)})
}

pub(crate) fn command_json(command: &Command) -> Value {
    json!({
        "title": command.title,
        "command": command.command,
        "arguments": command.arguments,
    })
}
