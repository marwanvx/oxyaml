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

use std::ops::Range;

use text_size::TextSize;

/// What one column counts (the negotiated LSP position encoding).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnUnit {
    /// UTF-8 bytes.
    Utf8,
    /// UTF-16 code units.
    Utf16,
}

/// A zero-based line and a column in a [`ColumnUnit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineCol {
    pub line: u32,
    pub col: u32,
}

/// The start offset of every line of one text, plus cumulative non-ASCII widths for O(log W)
/// UTF-16 conversions (O(1) on pure-ASCII texts). Update it with the text; every
/// conversion takes the text it was built from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineIndex {
    line_starts: Vec<TextSize>,
    /// Cumulative `(byte_end, excess)` for non-ASCII chars, where `excess = utf8_bytes - utf16_units`.
    wide: Vec<(TextSize, TextSize)>,
}

impl LineIndex {
    #[must_use]
    pub fn new(text: &str) -> Self {
        let mut line_starts = vec![TextSize::new(0)];
        line_starts.extend(line_breaks(text, 0..text.len()));
        Self {
            line_starts,
            wide: compute_wide(text),
        }
    }

    /// Replaces a byte range and updates the index by rescanning the replacement and both sides of
    /// the splice, where an edit can split or join a CRLF.
    ///
    /// # Panics
    /// The index must describe `text`, and the range must be valid for `String::replace_range`.
    pub fn replace(&mut self, text: &mut String, range: Range<usize>, replacement: &str) {
        let scan_start = range.start.saturating_sub(1);
        let scan_end = range.end.saturating_add(1).min(text.len());
        let new_end = range.start + replacement.len();
        let new_scan_end = new_end + (scan_end - range.end);
        let first_line = self
            .line_starts
            .partition_point(|&at| usize::from(at) <= scan_start);
        let past_line = self
            .line_starts
            .partition_point(|&at| usize::from(at) <= scan_end);
        text.replace_range(range.clone(), replacement);
        if new_end < range.end {
            let removed = offset(range.end - new_end);
            for at in &mut self.line_starts[past_line..] {
                *at -= removed;
            }
        } else if new_end > range.end {
            let added = u32::from(offset(new_end - range.end));
            for at in &mut self.line_starts[past_line..] {
                *at = TextSize::new(u32::from(*at).saturating_add(added));
            }
        }
        self.line_starts.splice(
            first_line..past_line,
            line_breaks(text, scan_start..new_scan_end),
        );

        if self.wide.is_empty() && replacement.is_ascii() {
            return;
        }
        let prefix = self
            .wide
            .partition_point(|&(at, _)| usize::from(at) <= range.start);
        let suffix = self
            .wide
            .partition_point(|&(at, _)| usize::from(at) <= range.end);
        let excess_at = |n: usize| n.checked_sub(1).map_or(0, |i| usize::from(self.wide[i].1));
        let initial_excess = excess_at(prefix);
        let old_excess = excess_at(suffix);
        let mut new_excess = initial_excess;
        let inserted = wide_offsets(replacement, range.start, &mut new_excess).collect::<Vec<_>>();
        if new_end != range.end || old_excess != new_excess {
            for (at, excess) in &mut self.wide[suffix..] {
                *at = shifted(*at, range.end, new_end);
                *excess = shifted(*excess, old_excess, new_excess);
            }
        }
        self.wide.splice(prefix..suffix, inserted);
    }

    pub(crate) fn from_parser_starts(text: &str, starts: &[usize]) -> Self {
        Self {
            line_starts: starts.iter().copied().map(offset).collect(),
            wide: compute_wide(text),
        }
    }

    /// Cumulative UTF-16 code units before `byte` (assuming `byte` is on a UTF-8 char boundary).
    #[must_use]
    pub fn utf16_offset(&self, byte: usize) -> usize {
        if self.wide.is_empty() {
            return byte;
        }
        let past = self
            .wide
            .partition_point(|&(end, _)| usize::from(end) <= byte);
        byte - past
            .checked_sub(1)
            .map_or(0, |i| usize::from(self.wide[i].1))
    }

    /// Byte offset of global UTF-16 code unit offset `utf16_offset`, clamped to `text.len()` and
    /// snapped to the start of the enclosing character when landing inside a surrogate pair.
    #[must_use]
    pub fn byte_at_utf16(&self, text: &str, utf16_offset: usize) -> usize {
        if self.wide.is_empty() {
            return utf16_offset.min(text.len());
        }
        let past = self.wide.partition_point(|&(end, excess)| {
            usize::from(end) - usize::from(excess) <= utf16_offset
        });
        let excess_before = past
            .checked_sub(1)
            .map_or(0, |i| usize::from(self.wide[i].1));
        let mut byte = utf16_offset.saturating_add(excess_before).min(text.len());
        while !text.is_char_boundary(byte) {
            byte -= 1;
        }
        byte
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
        let end = match unit {
            ColumnUnit::Utf8 => {
                let mut end = start.saturating_add(at.col as usize).min(next_line);
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                end
            }
            ColumnUnit::Utf16 => {
                if self.wide.is_empty() {
                    start.saturating_add(at.col as usize).min(next_line)
                } else {
                    let start_u16 = self.utf16_offset(start);
                    let next_u16 = self.utf16_offset(next_line);
                    let target_u16 = start_u16.saturating_add(at.col as usize).min(next_u16);
                    self.byte_at_utf16(text, target_u16)
                }
            }
        };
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
        let col = match unit {
            ColumnUnit::Utf8 => at - start,
            ColumnUnit::Utf16 => self.utf16_offset(at) - self.utf16_offset(start),
        };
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

fn compute_wide(text: &str) -> Vec<(TextSize, TextSize)> {
    if text.is_ascii() {
        return Vec::new();
    }
    wide_offsets(text, 0, &mut 0).collect()
}

fn wide_offsets<'a>(
    text: &'a str,
    start: usize,
    excess: &'a mut usize,
) -> impl Iterator<Item = (TextSize, TextSize)> + 'a {
    text.char_indices()
        .filter(|(_, c)| !c.is_ascii())
        .map(move |(byte, c)| {
            *excess += c.len_utf8() - c.len_utf16();
            (offset(start + byte + c.len_utf8()), offset(*excess))
        })
}

fn line_breaks(text: &str, range: Range<usize>) -> impl Iterator<Item = TextSize> + '_ {
    let bytes = text.as_bytes();
    let start = range.start;
    bytes[range]
        .iter()
        .enumerate()
        .filter_map(move |(i, &byte)| {
            let end = start + i + 1;
            (byte == b'\n' || (byte == b'\r' && bytes.get(end) != Some(&b'\n')))
                .then(|| offset(end))
        })
}

fn shifted(value: TextSize, old_end: usize, new_end: usize) -> TextSize {
    offset(usize::from(value).saturating_sub(old_end) + new_end)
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
    fn edits_update_the_index_across_crlf_and_unicode_boundaries() {
        let original = "é\r😀x\r\nǆ\nlast";
        for start in (0..=original.len()).filter(|&at| original.is_char_boundary(at)) {
            for end in (start..=original.len()).filter(|&at| original.is_char_boundary(at)) {
                for replacement in ["", "\n", "\r", "\r\n", "😀é\rline"] {
                    let mut text = original.to_owned();
                    let mut index = LineIndex::new(&text);
                    index.replace(&mut text, start..end, replacement);
                    assert_eq!(
                        index,
                        LineIndex::new(&text),
                        "{start}..{end} replaced with {replacement:?}"
                    );
                }
            }
        }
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

    #[test]
    fn utf16_offset_and_byte_at_utf16_handle_surrogate_pairs() {
        let text = "a😀é\r\nb";
        let index = LineIndex::new(text);
        assert_eq!(index.utf16_offset(0), 0);
        assert_eq!(index.utf16_offset(1), 1);
        assert_eq!(index.utf16_offset(5), 3);
        assert_eq!(index.utf16_offset(7), 4);
        assert_eq!(index.utf16_offset(10), 7);
        assert_eq!(index.byte_at_utf16(text, 0), 0);
        assert_eq!(index.byte_at_utf16(text, 1), 1);
        assert_eq!(index.byte_at_utf16(text, 2), 1); // snaps inside surrogate pair
        assert_eq!(index.byte_at_utf16(text, 3), 5);
        assert_eq!(index.byte_at_utf16(text, 4), 7);
        assert_eq!(index.byte_at_utf16(text, 99), text.len());
    }

    #[test]
    fn long_single_line_conversions_are_sublinear() {
        use std::fmt::Write as _;
        use std::time::{Duration, Instant};

        let mut ascii = String::from("{");
        for i in 0..45_000 {
            if i > 0 {
                ascii.push_str(", ");
            }
            let _ = write!(ascii, "k{i}: {i}");
        }
        ascii.push('}');
        assert!(ascii.len() > 500_000);

        let unicode = "😀é".repeat(50_000);

        let start = Instant::now();
        for text in [&ascii, &unicode] {
            let index = LineIndex::new(text);
            let step = (text.len() / 20_000).max(1);
            for offset in (0..text.len()).step_by(step) {
                for unit in [U8, U16] {
                    let pos =
                        index.line_col(text, TextSize::new(u32::try_from(offset).unwrap()), unit);
                    let back = usize::from(index.offset(text, pos, unit));
                    assert!(back <= offset);
                }
            }
        }
        let elapsed = start.elapsed();
        assert!(elapsed < Duration::from_secs(1), "took {elapsed:?}");
    }
}
