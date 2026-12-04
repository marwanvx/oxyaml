//! `textDocument/foldingRange`: port of `services/yamlFolding.js`.

use std::collections::BTreeMap;

use oxyaml_syntax::{AstKind, ParsedFile, TextRange, cst, is_js_space};

use crate::doc_text::{Document, Range, Text};
use crate::messages;

/// What yls does when a file of several documents has an empty one: `createNormalizedFolding(document, ymlDoc.root)`
/// reads `undefined.offset` and the request fails.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FoldingError {
    /// `Cannot read properties of undefined (reading 'offset')`
    EmptyDocumentInMultiDocumentFile,
}

impl FoldingError {
    /// The JS `TypeError` message.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::EmptyDocumentInMultiDocumentFile => messages::FOLDING_EMPTY_DOCUMENT,
        }
    }
}

/// A structural fold uses syntax offsets; a marker fold spans whole lines.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FoldingRange {
    Structure(Range),
    Region { start_line: u32, end_line: u32 },
}

/// # Errors
/// A file of several documents with an empty one (see [`FoldingError`]).
///
/// The ranges (`FoldingRange.create(startLine, endLine, startCharacter, endCharacter)`), cut to `limit`, and whether
/// they were (`onRangeLimitExceeded`). `Ok(None)` when `cancelled` turned true.
pub fn folding_ranges(
    file: &ParsedFile,
    document: Document<'_>,
    limit: u32,
    fold_regions: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<(Vec<FoldingRange>, bool)>, FoldingError> {
    let text = Text::new(document);
    let mut result = Vec::new();
    let mut visited = 0_u32;
    let mut stopped = false;
    for yaml_document in &file.documents {
        let ast = &yaml_document.ast;
        if file.documents.len() > 1 {
            let root = ast
                .root()
                .ok_or(FoldingError::EmptyDocumentInMultiDocumentFile)?;
            result.push(FoldingRange::Structure(normalized(
                text,
                ast.node(root).range(),
            )));
        }
        ast.visit(|_, node| {
            visited += 1;
            if visited.is_multiple_of(1024) && cancelled() {
                stopped = true;
                return false;
            }
            let range = node.range();
            if matches!(node.kind, AstKind::Object { .. })
                && node
                    .parent
                    .is_some_and(|p| matches!(ast.node(p).kind, AstKind::Array { .. }))
            {
                result.push(FoldingRange::Structure(normalized(text, range)));
            }
            if let AstKind::Property {
                value: Some(value), ..
            } = &node.kind
            {
                match &ast.node(*value).kind {
                    AstKind::Array { .. } | AstKind::Object { .. } => {
                        result.push(FoldingRange::Structure(normalized(text, range)));
                    }
                    AstKind::String(_) => {
                        // Multi-line strings only.
                        if text.position_at(range.start()).line
                            != text.position_at(ast.node(*value).end()).line
                        {
                            result.push(FoldingRange::Structure(normalized(text, range)));
                        }
                    }
                    _ => {}
                }
            }
            true
        });
        if stopped {
            return Ok(None);
        }
    }
    if fold_regions {
        let Some(regions) = marker_regions(text, cancelled) else {
            return Ok(None);
        };
        add_marker_regions(&mut result, regions);
    }
    let limit = limit as usize;
    if result.len() <= limit {
        return Ok(Some((result, false)));
    }
    result.truncate(limit);
    Ok(Some((result, true)))
}

fn add_marker_regions(result: &mut Vec<FoldingRange>, regions: Vec<(u32, u32)>) {
    if regions.is_empty() {
        return;
    }
    let mut boundaries = BTreeMap::new();
    for &(start, end) in &regions {
        boundaries.insert((start, false), Some((start, end)));
        boundaries.insert((end, true), None);
    }
    let mut active = Vec::new();
    for region in boundaries.values_mut() {
        if let Some(opened) = *region {
            active.push(opened);
        } else {
            active.pop();
            *region = active.last().copied();
        }
    }
    let active_at = |line, after_close| {
        boundaries
            .range(..=(line, after_close))
            .next_back()
            .and_then(|(_, region)| *region)
    };
    // VS Code drops crossing folds. Give explicit markers precedence over inferred folds.
    result.retain(|fold| {
        let FoldingRange::Structure(range) = fold else {
            return true;
        };
        let start = range.start.line;
        let end = range.end.line;
        active_at(start, false)
            .is_none_or(|(region_start, region_end)| region_start < start && region_end >= end)
            && active_at(end, true).is_none_or(|(region_start, _)| region_start <= start)
    });
    result.extend(
        regions
            .into_iter()
            .map(|(start_line, end_line)| FoldingRange::Region {
                start_line,
                end_line,
            }),
    );
}

/// `createNormalizedFolding`: the range of the node without its trailing whitespace.
fn normalized(text: Text<'_>, range: TextRange) -> Range {
    let fragment = text.get_text(range.start(), range.end());
    let trailing = fragment.len() - fragment.trim_end_matches(is_js_space).len();
    Range {
        start: text.position_at(range.start()),
        end: text.position_at(usize::from(range.end()).saturating_sub(trailing)),
    }
}

// VS Code's YAML folding markers use case-sensitive words after a line-leading hash.
fn marker_regions(text: Text<'_>, cancelled: &dyn Fn() -> bool) -> Option<Vec<(u32, u32)>> {
    if cancelled() {
        return None;
    }
    let source = text.text();
    let mut starts = Vec::new();
    let mut ranges = Vec::new();
    cst::visit_comments(source, |offset, comment| {
        let comment = comment[1..].trim_start_matches(is_js_space);
        let start = starts_with_marker(comment, "region");
        if !start && !starts_with_marker(comment, "endregion") {
            return;
        }
        let (line, line_start) = text.line_index().raw_line_start(offset);
        if !source[line_start..offset].chars().all(is_js_space) {
            return;
        }
        let line = u32::try_from(line).unwrap_or(u32::MAX);
        if start {
            starts.push(line);
        } else if let Some(start) = starts.pop() {
            ranges.push((start, line));
        }
    });
    if cancelled() {
        return None;
    }
    ranges.sort_unstable();
    Some(ranges)
}

fn starts_with_marker(comment: &str, marker: &str) -> bool {
    comment
        .strip_prefix(marker)
        .is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
}

#[cfg(test)]
mod tests {
    use oxyaml_syntax::{ColumnUnit, LineIndex};

    use super::*;

    fn regions(text: &str) -> Vec<(u32, u32)> {
        let index = LineIndex::new(text);
        marker_regions(
            Text::new(Document {
                text,
                line_index: &index,
                unit: ColumnUnit::Utf16,
            }),
            &|| false,
        )
        .expect("region scan was not cancelled")
    }

    #[test]
    fn pairs_nested_markers_with_the_nearest_open_region() {
        let text = "#region outer\na:\n  # region inner\n  b: c\n  # endregion\n#endregion\n";
        assert_eq!(regions(text), [(0, 5), (2, 4)]);
    }

    #[test]
    fn ignores_unmatched_markers() {
        assert_eq!(
            regions("# endregion\n#region unmatched\n#region paired\na: b\n#endregion"),
            [(2, 4)]
        );
    }

    #[test]
    fn recognizes_labels_and_word_boundaries() {
        let text = concat!(
            "#Region\n",
            "#region-extra\n",
            "x: true #endregion\n",
            "#endregion_suffix\n",
            "#region2\n",
            "# ENDREGION\n",
            "#\tendregion label",
        );
        assert_eq!(regions(text), [(1, 6)]);
    }

    #[test]
    fn ignores_marker_text_inside_block_and_quoted_scalars() {
        let text = concat!(
            "literal: |\n  #region\n  block text\n  #endregion\n",
            "quoted: \"quoted text\n  #region\n  #endregion\n  end\"\n",
            "#region actual\na: b\n#endregion",
        );
        assert_eq!(regions(text), [(8, 10)]);
    }

    #[test]
    fn handles_crlf_and_an_end_marker_without_a_trailing_newline() {
        assert_eq!(regions("# region\r\na: b\r\n# endregion"), [(0, 2)]);
    }
}
