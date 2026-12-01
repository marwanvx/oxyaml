//! Offsets of the parsed text to positions in the document: `TextDocument.positionAt` over yls's `TextBuffer`.

use oxyaml_syntax::LineCol;

use super::Document;
use crate::doc_text::Text;

/// Converts offsets of the parsed text to positions of the document. The two differ for a whitespace-only document,
/// which yls parses as `{<text>}` but whose positions it reads in the document: an offset there is a UTF-16 offset of
/// the wrapped text, clamped by `positionAt`.
pub(super) struct Positions<'a> {
    text: Text<'a>,
    /// The text that was parsed, when it is not the document's.
    wrapped: Option<&'a str>,
}

impl<'a> Positions<'a> {
    pub(super) fn new(document: Document<'a>, parsed: &'a str) -> Self {
        Self {
            text: Text::new(document),
            wrapped: (parsed.len() != document.text.len()).then_some(parsed),
        }
    }

    /// The document's own line helpers (`line_length`, `line_content`).
    pub(super) const fn text(&self) -> Text<'a> {
        self.text
    }

    /// `textDocument.positionAt(offset)` for an offset of the parsed text.
    pub(super) fn position_at(&self, offset: usize) -> LineCol {
        let byte = match self.wrapped {
            None => offset,
            Some(parsed) => self.document_offset(parsed, offset),
        };
        self.text.position_at(byte)
    }

    /// The byte of the document at the UTF-16 offset that `offset` has in the wrapped text.
    fn document_offset(&self, parsed: &str, offset: usize) -> usize {
        let mut at = offset.min(parsed.len());
        while !parsed.is_char_boundary(at) {
            at -= 1;
        }
        let target: usize = parsed[..at].chars().map(char::len_utf16).sum();
        let mut units = 0;
        for (byte, ch) in self.text.text().char_indices() {
            if units >= target {
                return byte;
            }
            units += ch.len_utf16();
        }
        self.text.text().len()
    }
}
