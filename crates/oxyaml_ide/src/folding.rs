//! `textDocument/foldingRange`: port of `services/yamlFolding.js`.

use oxyaml_syntax::{AstKind, ParsedFile, is_js_space};

use crate::diagnostics::Document;
use crate::doc_text::Text;

/// `FoldingRange.create(startLine, endLine, startCharacter, endCharacter)`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FoldingRange {
    pub start_line: u32,
    pub end_line: u32,
    pub start_character: u32,
    pub end_character: u32,
}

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
            Self::EmptyDocumentInMultiDocumentFile => {
                "Cannot read properties of undefined (reading 'offset')"
            }
        }
    }
}

/// # Errors
/// A file of several documents with an empty one (see [`FoldingError`]).
///
/// The ranges, cut to `limit`, and whether they were (`onRangeLimitExceeded`). `Ok(None)` when `cancelled` turned true.
pub fn folding_ranges(
    file: &ParsedFile,
    document: Document<'_>,
    limit: u32,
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
            let node = ast.node(root);
            result.push(normalized(text, node.offset.into(), node.length.into()));
        }
        ast.visit(|_, node| {
            visited += 1;
            if visited.is_multiple_of(1024) && cancelled() {
                stopped = true;
                return false;
            }
            let (offset, length): (u32, u32) = (node.offset.into(), node.length.into());
            if matches!(node.kind, AstKind::Object { .. })
                && node
                    .parent
                    .is_some_and(|p| matches!(ast.node(p).kind, AstKind::Array { .. }))
            {
                result.push(normalized(text, offset, length));
            }
            if let AstKind::Property {
                value: Some(value), ..
            } = &node.kind
            {
                match &ast.node(*value).kind {
                    AstKind::Array { .. } | AstKind::Object { .. } => {
                        result.push(normalized(text, offset, length));
                    }
                    AstKind::String(_) => {
                        let value = ast.node(*value);
                        let end = u32::from(value.offset).saturating_add(u32::from(value.length));
                        // a multi-line string
                        if text.position_at(offset as usize).line
                            != text.position_at(end as usize).line
                        {
                            result.push(normalized(text, offset, length));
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
    let limit = limit as usize;
    if result.len() <= limit {
        return Ok(Some((result, false)));
    }
    result.truncate(limit);
    Ok(Some((result, true)))
}

/// `createNormalizedFolding`: the range of the node without its trailing whitespace.
fn normalized(text: Text<'_>, offset: u32, length: u32) -> FoldingRange {
    let (offset, length) = (offset as usize, length as usize);
    let start = text.position_at(offset);
    let end = offset.saturating_add(length);
    let fragment = text.get_text(offset, end);
    let trailing = fragment.len() - fragment.trim_end_matches(is_js_space).len();
    let end = if trailing > 0 {
        text.position_at(end.saturating_sub(trailing))
    } else {
        text.position_at(end)
    };
    FoldingRange {
        start_line: start.line,
        end_line: end.line,
        start_character: start.col,
        end_character: end.col,
    }
}
