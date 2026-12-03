//! Line/column <-> byte offset conversion with the semantics of vscode-languageserver-textdocument
//! (the oracle's `TextDocument`): lines end at `\n`, `\r\n` or a lone `\r`; positions past the end
//! of a line or document clamp; a position never lands inside a line break.
//!
//! The `line-index` crate is not used: it breaks lines at `\n` only, so a file with lone `\r`
//! line breaks would get different lines than yls.
//!
//! A column that falls inside a multi-unit character (the second half of a surrogate pair in UTF-16,
//! a byte inside a multi-byte character in UTF-8) snaps to the start of that character. yls would
//! split the pair, which a Rust `str` cannot represent.

use text_size::TextSize;

/// What one column counts (the negotiated LSP position encoding).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnUnit {
    /// UTF-8 bytes.
    Utf8,
    /// UTF-16 code units.
    Utf16,
}

impl ColumnUnit {
    fn width(self, ch: char) -> usize {
        match self {
            Self::Utf8 => ch.len_utf8(),
            Self::Utf16 => ch.len_utf16(),
        }
    }
}

/// A zero-based line and a column in a [`ColumnUnit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineCol {
    pub line: u32,
    pub col: u32,
}

/// The start offset of every line of one text. Rebuild it when the text changes; every conversion
/// takes the text it was built from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineIndex {
    line_starts: Vec<TextSize>,
}

impl LineIndex {
    #[must_use]
    pub fn new(text: &str) -> Self {
        let bytes = text.as_bytes();
        let mut line_starts = vec![TextSize::new(0)];
        let mut index = 0;
        while index < bytes.len() {
            match bytes[index] {
                b'\r' if bytes.get(index + 1) == Some(&b'\n') => {
                    index += 1;
                    line_starts.push(offset(index + 1));
                }
                b'\r' | b'\n' => line_starts.push(offset(index + 1)),
                _ => {}
            }
            index += 1;
        }
        Self { line_starts }
    }

    pub(crate) fn from_parser_starts(starts: &[usize]) -> Self {
        Self {
            line_starts: starts.iter().copied().map(offset).collect(),
        }
    }

    /// The raw line containing a byte offset and its starting byte, without LSP end-of-line clamping.
    #[must_use]
    pub fn raw_line_start(&self, at: usize) -> (usize, usize) {
        let line = self
            .line_starts
            .partition_point(|&start| usize::from(start) <= at);
        (
            line.saturating_sub(1),
            line.checked_sub(1)
                .map_or(0, |i| usize::from(self.line_starts[i])),
        )
    }

    /// The number of lines; an empty text and a text ending in a line break each have a last,
    /// empty line.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// The byte offset of a position (`TextDocument.offsetAt`). A line past the end gives the end of
    /// the text; a column past the end of the line gives the end of the line, before its break.
    #[must_use]
    pub fn offset(&self, text: &str, at: LineCol, unit: ColumnUnit) -> TextSize {
        let Some(&line_start) = self.line_starts.get(at.line as usize) else {
            return offset(text.len());
        };
        let next_line = self
            .line_starts
            .get(at.line as usize + 1)
            .map_or(text.len(), |&start| usize::from(start));
        let start = usize::from(line_start);
        let mut end = start;
        let mut columns = 0_usize;
        for ch in text[start..next_line].chars() {
            let width = unit.width(ch);
            if columns + width > at.col as usize {
                break;
            }
            columns += width;
            end += ch.len_utf8();
        }
        offset(before_line_break(text, end, start))
    }

    /// The position of a byte offset (`TextDocument.positionAt`). An offset past the end is the end;
    /// one inside a character snaps to its start.
    #[must_use]
    pub fn line_col(&self, text: &str, at: TextSize, unit: ColumnUnit) -> LineCol {
        let mut at = usize::from(at).min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        let line = self
            .line_starts
            .partition_point(|&start| usize::from(start) <= at)
            - 1;
        let start = usize::from(self.line_starts[line]);
        let at = before_line_break(text, at, start);
        let col: usize = text[start..at].chars().map(|ch| unit.width(ch)).sum();
        LineCol {
            line: u32::try_from(line).unwrap_or(u32::MAX),
            col: u32::try_from(col).unwrap_or(u32::MAX),
        }
    }
}

impl LineIndex {
    /// `offsetAt(positionAt(at))` in bytes: `at` clamped to the text, snapped to a character start and moved in front
    /// of the line break it is inside or behind.
    #[must_use]
    pub fn snap(&self, text: &str, at: TextSize) -> TextSize {
        let mut at = usize::from(at).min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        let line = self
            .line_starts
            .partition_point(|&start| usize::from(start) <= at)
            - 1;
        offset(before_line_break(
            text,
            at,
            usize::from(self.line_starts[line]),
        ))
    }
}

/// `ensureBeforeEOL`: moves an offset in front of the line break bytes just before it.
fn before_line_break(text: &str, mut at: usize, line_start: usize) -> usize {
    let bytes = text.as_bytes();
    while at > line_start && matches!(bytes[at - 1], b'\r' | b'\n') {
        at -= 1;
    }
    at
}

fn offset(value: usize) -> TextSize {
    TextSize::try_from(value).unwrap_or_else(|_| TextSize::new(u32::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    const U16: ColumnUnit = ColumnUnit::Utf16;
    const U8: ColumnUnit = ColumnUnit::Utf8;

    fn at(text: &str, line: u32, col: u32, unit: ColumnUnit) -> usize {
        usize::from(LineIndex::new(text).offset(text, LineCol { line, col }, unit))
    }

    #[test]
    fn lines_end_at_lf_crlf_and_lone_cr() {
        assert_eq!(LineIndex::new("a\nb\r\nc\rd").line_count(), 4);
        assert_eq!(LineIndex::new("").line_count(), 1);
        assert_eq!(LineIndex::new("a\n").line_count(), 2);
    }

    #[test]
    fn offsets_clamp_like_textdocument() {
        let text = "ab\ncd";
        assert_eq!(
            at(text, 0, 99, U16),
            2,
            "column past the end stops before the break"
        );
        assert_eq!(at(text, 9, 0, U16), 5, "line past the end is the end");
        assert_eq!(at(text, 1, 99, U16), 5);
    }

    #[test]
    fn a_position_never_lands_inside_a_crlf() {
        let text = "ab\r\ncd";
        assert_eq!(at(text, 0, 3, U16), 2);
        assert_eq!(at(text, 1, 0, U16), 4);
    }

    #[test]
    fn columns_count_the_negotiated_unit() {
        let text = "a😀b"; // a, 4-byte emoji (2 UTF-16 units), b
        assert_eq!(at(text, 0, 3, U16), 5);
        assert_eq!(at(text, 0, 5, U8), 5);
    }

    #[test]
    fn a_column_inside_a_character_snaps_to_its_start() {
        let text = "a😀b";
        assert_eq!(at(text, 0, 2, U16), 1, "inside the surrogate pair");
        assert_eq!(at(text, 0, 3, U8), 1, "inside the UTF-8 sequence");
    }

    #[test]
    fn positions_round_trip_and_clamp() {
        let text = "é\r\n😀x";
        let index = LineIndex::new(text);
        let end = TextSize::new(u32::try_from(text.len()).unwrap());
        assert_eq!(index.line_col(text, end, U16), LineCol { line: 1, col: 3 });
        assert_eq!(
            index.line_col(text, TextSize::new(1000), U8),
            LineCol { line: 1, col: 5 }
        );
        assert_eq!(
            index.line_col(text, TextSize::new(3), U16),
            LineCol { line: 0, col: 1 },
            "between CR and LF"
        );
    }

    #[test]
    fn snap_equals_the_utf8_round_trip() {
        for text in ["é\r\n😀x", "a\rb\r\n\nc", "", "\n", "x😀\r"] {
            let index = LineIndex::new(text);
            for at in 0..=text.len() + 2 {
                let at = TextSize::new(u32::try_from(at).unwrap());
                let round_trip = index.offset(text, index.line_col(text, at, U8), U8);
                assert_eq!(index.snap(text, at), round_trip, "{text:?} at {at:?}");
            }
        }
    }
}
