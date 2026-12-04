//! `textDocument/foldingRange`: port of `services/yamlFolding.js`.

use oxyaml_syntax::{AstKind, ParsedFile, TextRange, is_js_space};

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

/// # Errors
/// A file of several documents with an empty one (see [`FoldingError`]).
///
/// The ranges (`FoldingRange.create(startLine, endLine, startCharacter, endCharacter)`), cut to `limit`, and whether
/// they were (`onRangeLimitExceeded`). `Ok(None)` when `cancelled` turned true.
pub fn folding_ranges(
    file: &ParsedFile,
    document: Document<'_>,
    limit: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<(Vec<Range>, bool)>, FoldingError> {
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
            result.push(normalized(text, ast.node(root).range()));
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
                result.push(normalized(text, range));
            }
            if let AstKind::Property {
                value: Some(value), ..
            } = &node.kind
            {
                match &ast.node(*value).kind {
                    AstKind::Array { .. } | AstKind::Object { .. } => {
                        result.push(normalized(text, range));
                    }
                    AstKind::String(_) => {
                        // Multi-line strings only.
                        if text.position_at(range.start()).line
                            != text.position_at(ast.node(*value).end()).line
                        {
                            result.push(normalized(text, range));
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
fn normalized(text: Text<'_>, range: TextRange) -> Range {
    let fragment = text.get_text(range.start(), range.end());
    let trailing = fragment.len() - fragment.trim_end_matches(is_js_space).len();
    Range {
        start: text.position_at(range.start()),
        end: text.position_at(usize::from(range.end()).saturating_sub(trailing)),
    }
}
