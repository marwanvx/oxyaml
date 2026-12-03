//! What the handlers share to talk to `oxyaml_ide`: the document it reads, the YAML version setting as a parser
//! version, and positions and ranges as LSP JSON.

use std::sync::Arc;

use oxyaml_ide::doc_text::{Document as IdeDocument, Range};
use oxyaml_settings::YamlVersion;
use oxyaml_syntax::{ColumnUnit, LineCol, ParseOptions, ParsedFile, Version};
use serde_json::{Value, json};

use crate::documents::Document;
use crate::session::Snapshot;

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
