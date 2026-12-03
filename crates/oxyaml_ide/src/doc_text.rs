//! The text of one document as yls's `TextDocument` reads it: offsets are bytes, positions are in the negotiated
//! encoding, and `getText` goes through `positionAt`/`offsetAt` like the original (an offset inside a line break moves
//! to before it). `Document` and `Range` are what every feature takes and returns.

use oxyaml_syntax::{ColumnUnit, LineCol, LineIndex, TextRange, TextSize};

/// A span of the document in the negotiated encoding (LSP `Range`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Range {
    pub start: LineCol,
    pub end: LineCol,
}

/// A single replacement, insertion or deletion in a document.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TextEdit {
    pub range: Range,
    pub new_text: String,
}

/// One open document as the features see it.
#[derive(Clone, Copy, Debug)]
pub struct Document<'a> {
    pub text: &'a str,
    pub line_index: &'a LineIndex,
    pub unit: ColumnUnit,
}

#[derive(Clone, Copy)]
pub(crate) struct Text<'a> {
    doc: Document<'a>,
}

pub(crate) fn to_size(offset: usize) -> TextSize {
    TextSize::try_from(offset).unwrap_or_else(|_| TextSize::new(u32::MAX))
}

impl<'a> Text<'a> {
    pub(crate) const fn new(doc: Document<'a>) -> Self {
        Self { doc }
    }

    pub(crate) const fn text(&self) -> &'a str {
        self.doc.text
    }

    pub(crate) const fn unit(&self) -> ColumnUnit {
        self.doc.unit
    }

    pub(crate) const fn line_index(&self) -> &'a LineIndex {
        self.doc.line_index
    }

    /// `positionAt(offset)` in the negotiated encoding.
    pub(crate) fn position_at(&self, offset: impl Into<usize>) -> LineCol {
        self.doc
            .line_index
            .line_col(self.doc.text, to_size(offset.into()), self.doc.unit)
    }

    /// `offsetAt(position)` for a position in the negotiated encoding.
    pub(crate) fn offset_at(&self, at: LineCol) -> usize {
        usize::from(self.doc.line_index.offset(self.doc.text, at, self.doc.unit))
    }

    /// `getText({ start: positionAt(from), end: positionAt(to) })`; JS `substring` swaps reversed bounds.
    pub(crate) fn get_text(&self, from: impl Into<usize>, to: impl Into<usize>) -> &'a str {
        let snap =
            |offset: usize| usize::from(self.doc.line_index.snap(self.doc.text, to_size(offset)));
        let (a, b) = (snap(from.into()), snap(to.into()));
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        self.doc.text.get(a..b).unwrap_or("")
    }

    /// The range `positionAt(range.start())` to `positionAt(range.end())`.
    pub(crate) fn range_of(&self, range: TextRange) -> Range {
        Range {
            start: self.position_at(range.start()),
            end: self.position_at(range.end()),
        }
    }

    /// Byte offset of the start of `line` (the end of the text for a line that does not exist).
    pub(crate) fn line_start(&self, line: usize) -> usize {
        let line = u32::try_from(line).unwrap_or(u32::MAX);
        self.offset_at(LineCol { line, col: 0 })
    }

    /// The text of `line` including its line break; `None` past the last line.
    pub(crate) fn line_with_break(&self, line: usize) -> Option<&'a str> {
        let count = self.doc.line_index.line_count();
        if line >= count {
            return None;
        }
        let start = self.line_start(line);
        let end = if line + 1 < count {
            self.line_start(line + 1)
        } else {
            self.doc.text.len()
        };
        Some(&self.doc.text[start..end])
    }

    fn units(&self, text: &str) -> usize {
        match self.doc.unit {
            ColumnUnit::Utf8 => text.len(),
            ColumnUnit::Utf16 => text.chars().map(char::len_utf16).sum(),
        }
    }

    /// `TextBuffer.getLineLength(line)`: the distance to the next line start, so it counts the line break.
    pub(crate) fn line_length(&self, line: u32) -> u32 {
        let units = self.units(self.line_with_break(line as usize).unwrap_or(self.doc.text));
        u32::try_from(units).unwrap_or(u32::MAX)
    }

    /// `textBuffer.getLineContent(line)` without its trailing line break; `None` past the last line.
    pub(crate) fn line_content(&self, line: u32) -> Option<&'a str> {
        Some(
            self.line_with_break(line as usize)?
                .trim_end_matches(['\r', '\n']),
        )
    }
}
