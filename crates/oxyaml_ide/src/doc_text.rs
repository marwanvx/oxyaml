//! The text of one document as yls's `TextDocument` reads it: offsets are bytes, positions are in the negotiated
//! encoding, and `getText` goes through `positionAt`/`offsetAt` like the original (an offset inside a line break moves
//! to before it).

use oxyaml_syntax::{ColumnUnit, LineCol, TextSize};

use crate::diagnostics::{Document, Range};

#[derive(Clone, Copy)]
pub(crate) struct Text<'a> {
    doc: Document<'a>,
}

fn size(offset: usize) -> TextSize {
    TextSize::try_from(offset).unwrap_or_else(|_| TextSize::new(u32::MAX))
}

impl<'a> Text<'a> {
    pub(crate) const fn new(doc: Document<'a>) -> Self {
        Self { doc }
    }

    pub(crate) const fn text(&self) -> &'a str {
        self.doc.text
    }

    /// `positionAt(offset)` in the negotiated encoding.
    pub(crate) fn position_at(&self, offset: usize) -> LineCol {
        self.doc
            .line_index
            .line_col(self.doc.text, size(offset), self.doc.unit)
    }

    /// `offsetAt(position)` for a position in the negotiated encoding.
    pub(crate) fn offset_at(&self, at: LineCol) -> usize {
        usize::from(self.doc.line_index.offset(self.doc.text, at, self.doc.unit))
    }

    /// `offsetAt(positionAt(offset))`.
    pub(crate) fn snap(&self, offset: usize) -> usize {
        let at = self
            .doc
            .line_index
            .line_col(self.doc.text, size(offset), ColumnUnit::Utf8);
        usize::from(
            self.doc
                .line_index
                .offset(self.doc.text, at, ColumnUnit::Utf8),
        )
    }

    /// `getText({ start: positionAt(from), end: positionAt(to) })`; JS `substring` swaps reversed bounds.
    pub(crate) fn get_text(&self, from: usize, to: usize) -> &'a str {
        let (a, b) = (self.snap(from), self.snap(to));
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        self.doc.text.get(a..b).unwrap_or("")
    }

    /// The range `positionAt(offset)` to `positionAt(offset + length)`.
    pub(crate) fn range(&self, offset: usize, length: usize) -> Range {
        Range {
            start: self.position_at(offset),
            end: self.position_at(offset.saturating_add(length)),
        }
    }
}
