//! `textDocument/prepareRename` and `textDocument/rename`: port of `services/yamlRename.ts`.

use oxyaml_syntax::{LineCol, NodeKind, ParsedFile, TextRange, YamlDocument};
use thiserror::Error;

use crate::anchors::{AnchorEntry, AnchorIndex, node_from_position};
use crate::cursor::match_offset_to_document;
use crate::doc_text::{Document, Range, Text, to_size};

/// A single `TextEdit` within the renamed document.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TextEdit {
    pub range: Range,
    pub new_text: String,
}

/// Errors returned by [`rename`], matching yls's `ResponseError`.
#[derive(Clone, PartialEq, Eq, Debug, Error)]
pub enum RenameError {
    #[error("{}", crate::messages::invalid_anchor_char(.0))]
    InvalidAnchorChar(String),
}

struct RenameTarget<'a> {
    anchor_idx: usize,
    token_range: TextRange,
    index: AnchorIndex<'a>,
}

/// `YamlRename.prepareRename(document, params)`.
#[must_use]
pub fn prepare_rename(
    file: &ParsedFile,
    document: Document<'_>,
    position: LineCol,
) -> Option<Range> {
    let text = Text::new(document);
    let target = find_target(file, text, position)?;
    let _anchor = target.index.anchor_token(target.anchor_idx, true).ok()??;
    Some(name_range(text, target.token_range))
}

/// `YamlRename.doRename(document, params)`.
///
/// # Errors
/// Returns [`RenameError::InvalidAnchorChar`] when `new_name` contains a YAML flow indicator or whitespace.
pub fn rename(
    file: &ParsedFile,
    document: Document<'_>,
    position: LineCol,
    new_name: &str,
) -> Result<Option<Vec<TextEdit>>, RenameError> {
    let text = Text::new(document);
    let Some(target) = find_target(file, text, position) else {
        return Ok(None);
    };
    let Ok(Some(anchor_token)) = target.index.anchor_token(target.anchor_idx, true) else {
        return Ok(None);
    };

    if let Some(invalid_char) = find_invalid_anchor_char(new_name) {
        return Err(RenameError::InvalidAnchorChar(invalid_char.to_owned()));
    }

    let mut edits = Vec::new();
    edits.push(TextEdit {
        range: name_range(text, anchor_token.first_range),
        new_text: new_name.to_owned(),
    });

    for entry in target.index.entries() {
        if let AnchorEntry::Alias {
            node,
            resolved: Some(idx),
            ..
        } = entry
            && *idx == target.anchor_idx
        {
            let alias_range = TextRange::new(node.range.start, node.range.value_end);
            edits.push(TextEdit {
                range: name_range(text, alias_range),
                new_text: new_name.to_owned(),
            });
        }
    }

    Ok(Some(edits))
}

fn find_target<'a>(
    file: &'a ParsedFile,
    text: Text<'_>,
    position: LineCol,
) -> Option<RenameTarget<'a>> {
    let offset = text.offset_at(position);
    let (_, yaml_doc) = match_offset_to_document(offset, file)?;
    let index = AnchorIndex::build(yaml_doc);

    if let Some(node) = node_from_position(yaml_doc, text, offset) {
        if matches!(node.kind, NodeKind::Alias(_)) {
            let token_range = TextRange::new(node.range.start, node.range.value_end);
            if is_offset_inside(token_range, offset) {
                let anchor_idx = index.resolve_alias(node)?;
                return Some(RenameTarget {
                    anchor_idx,
                    token_range,
                    index,
                });
            }
        }
        if node.anchor.as_ref().is_some_and(|a| !a.name.is_empty())
            && let Some(anchor_idx) = index.find_anchored(node)
        {
            let anchor_token = index.anchor_token(anchor_idx, true).ok()?;
            if let Some(anchor) = anchor_token
                && is_offset_inside(anchor.first_range, offset)
            {
                return Some(RenameTarget {
                    anchor_idx,
                    token_range: anchor.first_range,
                    index,
                });
            }
        }
    }

    find_by_token(yaml_doc, index, offset)
}

fn find_by_token<'a>(
    _yaml_doc: &'a YamlDocument,
    index: AnchorIndex<'a>,
    offset: usize,
) -> Option<RenameTarget<'a>> {
    let mut found: Option<(usize, TextRange)> = None;
    for (entry_idx, entry) in index.entries().iter().enumerate() {
        match entry {
            AnchorEntry::Alias { node, resolved, .. } => {
                let token_range = TextRange::new(node.range.start, node.range.value_end);
                if is_offset_inside(token_range, offset)
                    && let Some(anchor_idx) = *resolved
                {
                    found = Some((anchor_idx, token_range));
                    break;
                }
            }
            AnchorEntry::Anchored { .. } => {
                let anchor_token = index.anchor_token(entry_idx, true).ok()?;
                if let Some(anchor) = anchor_token
                    && is_offset_inside(anchor.first_range, offset)
                {
                    found = Some((entry_idx, anchor.first_range));
                    break;
                }
            }
        }
    }
    found.map(|(anchor_idx, token_range)| RenameTarget {
        anchor_idx,
        token_range,
        index,
    })
}

fn name_range(text: Text<'_>, token_range: TextRange) -> Range {
    // Skip leading '&' or '*' (1 byte / 1 UTF-16 code unit).
    let start = usize::from(token_range.start()) + 1;
    let end = usize::from(token_range.end());
    text.range_of(TextRange::new(to_size(start), to_size(end)))
}

fn is_offset_inside(range: TextRange, offset: usize) -> bool {
    usize::from(range.start()) <= offset && offset <= usize::from(range.end())
}

/// YAML 1.2.2 `ns-anchor-char` exclusions checked by yls (`yamlRename.ts`).
fn find_invalid_anchor_char(name: &str) -> Option<&'static str> {
    const INVALID: [(char, &str); 7] = [
        ('[', "["),
        (']', "]"),
        ('{', "{"),
        ('}', "}"),
        (',', ","),
        (' ', "space"),
        ('\t', "tab"),
    ];
    INVALID
        .iter()
        .find_map(|&(ch, label)| name.contains(ch).then_some(label))
}

#[cfg(test)]
mod tests {
    use oxyaml_syntax::{ColumnUnit, LineIndex, ParseOptions, parse_with};

    use super::*;

    fn apply_edits(text: &str, unit: ColumnUnit, edits: &[TextEdit]) -> String {
        let index = LineIndex::new(text);
        let mut sorted: Vec<(&TextEdit, usize, usize)> = edits
            .iter()
            .map(|e| {
                let start = usize::from(index.offset(text, e.range.start, unit));
                let end = usize::from(index.offset(text, e.range.end, unit));
                (e, start, end)
            })
            .collect();
        sorted.sort_by_key(|a| std::cmp::Reverse(a.1));
        let mut out = text.to_owned();
        for (edit, start, end) in sorted {
            out.replace_range(start..end, &edit.new_text);
        }
        out
    }

    fn run_prepare(text: &str, line: u32, col: u32) -> Option<Range> {
        let index = LineIndex::new(text);
        let document = Document {
            text,
            line_index: &index,
            unit: ColumnUnit::Utf16,
        };
        let file = parse_with(text, &ParseOptions::default(), Some(text));
        prepare_rename(&file, document, LineCol { line, col })
    }

    fn run_rename(
        text: &str,
        line: u32,
        col: u32,
        new_name: &str,
    ) -> Result<Option<Vec<TextEdit>>, RenameError> {
        let index = LineIndex::new(text);
        let document = Document {
            text,
            line_index: &index,
            unit: ColumnUnit::Utf16,
        };
        let file = parse_with(text, &ParseOptions::default(), Some(text));
        rename(&file, document, LineCol { line, col }, new_name)
    }

    // Translated from yls-src/test/yamlRename.test.ts
    #[test]
    fn renames_anchor_and_aliases_when_invoked_on_alias() {
        let text = "foo: &a value\nbar: *a\nbaz: *a\n";
        let edits = run_rename(text, 1, 6, "renamed").unwrap().unwrap();
        assert_eq!(edits.len(), 3);
        assert_eq!(
            apply_edits(text, ColumnUnit::Utf16, &edits),
            "foo: &renamed value\nbar: *renamed\nbaz: *renamed\n"
        );
    }

    #[test]
    fn renames_when_cursor_is_on_anchor_token() {
        let text = "foo: &bar value\nbar: *bar\n";
        let edits = run_rename(text, 0, 6, "newName").unwrap().unwrap();
        assert_eq!(edits.len(), 2);
        assert_eq!(
            apply_edits(text, ColumnUnit::Utf16, &edits),
            "foo: &newName value\nbar: *newName\n"
        );
    }

    #[test]
    fn limits_rename_to_current_yaml_document() {
        let text = "---\nfoo: &a 1\nbar: *a\n---\nfoo: &b 1\nbar: *b\n";
        let edits = run_rename(text, 5, 6, "c").unwrap().unwrap();
        assert_eq!(
            apply_edits(text, ColumnUnit::Utf16, &edits),
            "---\nfoo: &a 1\nbar: *a\n---\nfoo: &c 1\nbar: *c\n"
        );
    }

    #[test]
    fn returns_null_for_unresolved_alias() {
        let text = "*missing\n";
        assert_eq!(run_rename(text, 0, 1, "new").unwrap(), None);
    }

    #[test]
    fn prepare_rename_rejects_non_alias_anchor_positions() {
        assert_eq!(run_prepare("foo: bar\n", 0, 1), None);
    }

    #[test]
    fn rejects_invalid_anchor_names_with_flow_indicator_or_whitespace() {
        let text = "foo: &bar value\n";
        let cases = [
            ("name[0]", "["),
            ("name]", "]"),
            ("name{key}", "{"),
            ("name}", "}"),
            ("name,other", ","),
            ("has space", "space"),
            ("has\ttab", "tab"),
        ];
        for (invalid_name, ch) in cases {
            let err = run_rename(text, 0, 6, invalid_name).unwrap_err();
            assert_eq!(
                err.to_string(),
                format!("Anchor name cannot contain '{ch}'")
            );
        }
    }

    #[test]
    fn allows_anchor_names_with_valid_special_characters() {
        let text = "foo: &bar value\nref: *bar\n";
        let edits = run_rename(text, 0, 6, "*anchor&name").unwrap().unwrap();
        assert_eq!(edits.len(), 2);
        assert_eq!(
            apply_edits(text, ColumnUnit::Utf16, &edits),
            "foo: &*anchor&name value\nref: **anchor&name\n"
        );
    }
}
