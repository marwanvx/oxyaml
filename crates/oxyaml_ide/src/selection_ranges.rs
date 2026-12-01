//! `textDocument/selectionRange`: port of `services/yamlSelectionRanges.js`.

use oxyaml_syntax::{AstId, AstKind, LineCol, ParsedFile, js_trim};

use crate::diagnostics::{Document, Range};
use crate::doc_text::Text;

/// The selection ranges of one position, from the outermost to the innermost (the one to return).
pub type Chain = Vec<Range>;

/// `getSelectionRanges`: one chain per position. `None` when `cancelled` turned true.
pub fn selection_ranges(
    file: &ParsedFile,
    document: Document<'_>,
    positions: &[LineCol],
    cancelled: &dyn Fn() -> bool,
) -> Option<Vec<Chain>> {
    let text = Text::new(document);
    let mut chains = Vec::with_capacity(positions.len());
    for position in positions {
        if cancelled() {
            return None;
        }
        let mut chain = ranges_at(file, text, *position, cancelled)?;
        if chain.is_empty() {
            chain.push(Range {
                start: *position,
                end: *position,
            });
        }
        chains.push(chain);
    }
    Some(chains)
}

fn ranges_at(
    file: &ParsedFile,
    text: Text<'_>,
    position: LineCol,
    cancelled: &dyn Fn() -> bool,
) -> Option<Chain> {
    let offset = text.offset_at(position);
    let mut result: Vec<Range> = Vec::new();
    for yaml_document in &file.documents {
        let ast = &yaml_document.ast;
        let mut current: Option<AstId> = None;
        let mut override_start: Option<usize> = None;
        let mut visited = 0_u32;
        let mut stopped = false;
        ast.visit(|id, node| {
            visited += 1;
            if visited.is_multiple_of(1024) && cancelled() {
                stopped = true;
                return false;
            }
            let node_offset = u32::from(node.offset) as usize;
            let end_offset = node_offset.saturating_add(u32::from(node.length) as usize);
            // end offset doesn't reach the cursor
            if end_offset < offset {
                return true;
            }
            // ending at a new line: the cursor on the next line is not in the node
            if text.get_text(end_offset.saturating_sub(1), end_offset) == "\n"
                && end_offset.saturating_sub(1) < offset
            {
                return true;
            }
            let mut start = node_offset;
            if start > offset {
                let special = start_for_special_cases(ast, text, id, position);
                match special {
                    // JS: `!newOffset || newOffset > offset`
                    Some(new) if new != 0 && new <= offset => start = new,
                    _ => return true,
                }
            }
            // allow equal for children to override
            if current.is_none_or(|c| start >= u32::from(ast.node(c).offset) as usize) {
                current = Some(id);
                override_start = Some(start);
            }
            true
        });
        if stopped {
            return None;
        }
        while let Some(node_id) = current {
            let node = ast.node(node_id);
            let start = override_start.unwrap_or(u32::from(node.offset) as usize);
            let end = u32::from(node.offset) as usize + u32::from(node.length) as usize;
            let mut range = Range {
                start: text.position_at(start),
                end: text.position_at(end),
            };
            let slice = text.get_text(start, end);
            let trimmed = trim_end_new_line(slice);
            let trimmed_end = start + trimmed.len();
            if trimmed_end >= offset {
                range.end = text.position_at(trimmed_end);
            }
            let surrounded =
                |open: &str, close: &str| trimmed.starts_with(open) && trimmed.ends_with(close);
            let jump = match node.kind {
                AstKind::String(_) => surrounded("'", "'") || surrounded("\"", "\""),
                AstKind::Object { .. } => surrounded("{", "}"),
                AstKind::Array { .. } => surrounded("[", "]"),
                _ => false,
            };
            if jump {
                result.push(Range {
                    start: text.position_at(start + 1),
                    end: text.position_at(end.saturating_sub(1)),
                });
            }
            result.push(range);
            current = node.parent;
            override_start = None;
        }
        // a position can't be in multiple documents
        if !result.is_empty() {
            break;
        }
    }
    result.reverse();
    Some(result)
}

/// `getStartOffsetForSpecialCases`.
fn start_for_special_cases(
    ast: &oxyaml_syntax::Ast,
    text: Text<'_>,
    id: AstId,
    position: LineCol,
) -> Option<usize> {
    let node = ast.node(id);
    let node_offset = u32::from(node.offset) as usize;
    let node_start = text.position_at(node_offset);
    if node_start.line != position.line {
        return None;
    }
    if node
        .parent
        .is_some_and(|p| matches!(ast.node(p).kind, AstKind::Array { .. }))
        && text.get_text(node_offset.saturating_sub(2), node_offset) == "- "
    {
        return Some(node_offset - 2);
    }
    if matches!(node.kind, AstKind::Array { .. } | AstKind::Object { .. }) {
        let line_beginning = LineCol {
            line: node_start.line,
            col: 0,
        };
        let begin = text.offset_at(line_beginning);
        if js_trim(text.get_text(begin, node_offset)).is_empty() {
            return Some(begin);
        }
    }
    None
}

fn trim_end_new_line(text: &str) -> &str {
    text.strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'))
        .unwrap_or(text)
}
