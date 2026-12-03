//! Workspace edits and LSP edit/range JSON helpers shared by IDE features.

use oxyaml_syntax::LineCol;
use serde_json::{Value, json};

use crate::doc_text::{Range, TextEdit};

/// `createWorkspaceEdit` in yls `services/yamlCodeActions.ts`.
#[must_use]
pub fn create_workspace_edit(uri: &str, edits: impl IntoIterator<Item = TextEdit>) -> Value {
    let edits = edits
        .into_iter()
        .map(|edit| text_edit_json(&edit))
        .collect::<Vec<_>>();
    json!({"changes": {uri: edits}})
}

/// Serializes a single [`TextEdit`] to LSP JSON.
#[must_use]
pub fn text_edit_json(edit: &TextEdit) -> Value {
    json!({"range": range_json(edit.range), "newText": edit.new_text})
}

/// Serializes a [`LineCol`] position to LSP JSON.
#[must_use]
pub fn position_json(at: LineCol) -> Value {
    json!({"line": at.line, "character": at.col})
}

/// Serializes a [`Range`] to LSP JSON.
#[must_use]
pub fn range_json(range: Range) -> Value {
    json!({"start": position_json(range.start), "end": position_json(range.end)})
}
