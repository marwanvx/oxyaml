//! Workspace edits shared by IDE features.

use serde_json::{Value, json};

use crate::doc_text::{Range, TextEdit};

/// `createWorkspaceEdit` in yls `services/yamlCodeActions.ts`.
#[must_use]
pub fn create_workspace_edit(uri: &str, edits: impl IntoIterator<Item = TextEdit>) -> Value {
    let edits = edits
        .into_iter()
        .map(|edit| json!({"range": range_json(edit.range), "newText": edit.new_text}))
        .collect::<Vec<_>>();
    json!({"changes": {uri: edits}})
}

fn range_json(range: Range) -> Value {
    json!({
        "start": {"line": range.start.line, "character": range.start.col},
        "end": {"line": range.end.line, "character": range.end.col},
    })
}
