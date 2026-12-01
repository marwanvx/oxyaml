//! Offsets to positions in the document: `TextDocument.positionAt` and yls's `TextBuffer`.

use oxyaml_syntax::{ColumnUnit, LineCol, LineIndex, TextSize};

use super::Document;

/// Converts offsets of the parsed text to positions of the document. The two differ for a whitespace-only document,
/// which yls parses as `{<text>}` but whose positions it reads in the document: an offset there is a UTF-16 offset of
/// the wrapped text, clamped by `positionAt`.
pub(super) struct Positions<'a> {
    text: &'a str,
    index: &'a LineIndex,
    unit: ColumnUnit,
    /// The text that was parsed, when it is not `text`.
    wrapped: Option<&'a str>,
}

impl<'a> Positions<'a> {
    pub(super) fn new(document: Document<'a>, parsed: &'a str) -> Self {
        Self {
            text: document.text,
            index: document.line_index,
            unit: document.unit,
            wrapped: (parsed.len() != document.text.len()).then_some(parsed),
        }
    }

    /// `textDocument.positionAt(offset)` for an offset of the parsed text.
    pub(super) fn position_at(&self, offset: usize) -> LineCol {
        let byte = match self.wrapped {
            None => offset,
            Some(parsed) => self.document_offset(parsed, offset),
        };
        self.index.line_col(self.text, to_size(byte), self.unit)
    }

    /// The byte of the document at the UTF-16 offset that `offset` has in the wrapped text.
    fn document_offset(&self, parsed: &str, offset: usize) -> usize {
        let mut at = offset.min(parsed.len());
        while !parsed.is_char_boundary(at) {
            at -= 1;
        }
        let target: usize = parsed[..at].chars().map(char::len_utf16).sum();
        let mut units = 0;
        for (byte, ch) in self.text.char_indices() {
            if units >= target {
                return byte;
            }
            units += ch.len_utf16();
        }
        self.text.len()
    }

    /// Byte offset of the start of `line` (the end of the text for a line that does not exist).
    fn line_start(&self, line: usize) -> usize {
        let line = u32::try_from(line).unwrap_or(u32::MAX);
        usize::from(
            self.index
                .offset(self.text, LineCol { line, col: 0 }, self.unit),
        )
    }

    fn units(&self, text: &str) -> usize {
        match self.unit {
            ColumnUnit::Utf8 => text.len(),
            ColumnUnit::Utf16 => text.chars().map(char::len_utf16).sum(),
        }
    }

    /// `TextBuffer.getLineLength(line)`: the distance to the next line start, so it counts the line break.
    pub(super) fn line_length(&self, line: u32) -> u32 {
        let line = line as usize;
        let count = self.index.line_count();
        let units = if line >= count {
            self.units(self.text)
        } else {
            let start = self.line_start(line);
            let end = if line + 1 < count {
                self.line_start(line + 1)
            } else {
                self.text.len()
            };
            self.units(&self.text[start..end])
        };
        u32::try_from(units).unwrap_or(u32::MAX)
    }

    /// `textBuffer.getLineContent(line)` without its trailing line break; `None` past the last line.
    pub(super) fn line_content(&self, line: u32) -> Option<&'a str> {
        let line = line as usize;
        let count = self.index.line_count();
        if line >= count {
            return None;
        }
        let start = self.line_start(line);
        let end = if line + 1 < count {
            self.line_start(line + 1)
        } else {
            self.text.len()
        };
        Some(self.text[start..end].trim_end_matches(['\r', '\n']))
    }
}

fn to_size(byte: usize) -> TextSize {
    TextSize::try_from(byte).unwrap_or_else(|_| TextSize::new(u32::MAX))
}
