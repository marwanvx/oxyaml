//! Compares `LineIndex` with a literal port of vscode-languageserver-textdocument's `offsetAt` and
//! `positionAt` (working on UTF-16 code units, or on bytes for UTF-8) over random multibyte texts.

use oxyaml_syntax::{ColumnUnit, LineCol, LineIndex, TextSize};

/// xorshift: deterministic, no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        usize::try_from(self.next() % bound as u64).unwrap()
    }
}

const PIECES: [&str; 12] = [
    "a", "b", " ", ":", "\n", "\r", "\r\n", "é", "€", "😀", "日本", "key: v",
];

fn random_text(rng: &mut Rng) -> String {
    (0..rng.below(24))
        .map(|_| PIECES[rng.below(PIECES.len())])
        .collect()
}

/// The text as the units a column counts, and for each unit the byte offset where its character starts.
fn units(text: &str, unit: ColumnUnit) -> (Vec<u16>, Vec<usize>) {
    let mut values = Vec::new();
    let mut starts = Vec::new();
    for (byte, ch) in text.char_indices() {
        match unit {
            ColumnUnit::Utf16 => {
                let mut buffer = [0; 2];
                for value in ch.encode_utf16(&mut buffer) {
                    values.push(*value);
                    starts.push(byte);
                }
            }
            ColumnUnit::Utf8 => {
                for value in ch.to_string().bytes() {
                    values.push(u16::from(value));
                    starts.push(byte);
                }
            }
        }
    }
    starts.push(text.len());
    (values, starts)
}

fn is_eol(unit: u16) -> bool {
    unit == 10 || unit == 13
}

fn line_offsets(values: &[u16]) -> Vec<usize> {
    let mut result = vec![0];
    let mut i = 0;
    while i < values.len() {
        if is_eol(values[i]) {
            if values[i] == 13 && values.get(i + 1) == Some(&10) {
                i += 1;
            }
            result.push(i + 1);
        }
        i += 1;
    }
    result
}

fn ensure_before_eol(values: &[u16], mut offset: usize, line_offset: usize) -> usize {
    while offset > line_offset && is_eol(values[offset - 1]) {
        offset -= 1;
    }
    offset
}

/// `offsetAt` on code units; the result is a unit offset.
fn reference_offset_at(values: &[u16], line: usize, character: usize) -> usize {
    let lines = line_offsets(values);
    if line >= lines.len() {
        return values.len();
    }
    let line_offset = lines[line];
    if character == 0 {
        return line_offset;
    }
    let next = lines.get(line + 1).copied().unwrap_or(values.len());
    ensure_before_eol(values, (line_offset + character).min(next), line_offset)
}

/// `positionAt` on code units.
fn reference_position_at(values: &[u16], offset: usize) -> (usize, usize) {
    let offset = offset.min(values.len());
    let lines = line_offsets(values);
    let line = lines.partition_point(|&start| start <= offset) - 1;
    let offset = ensure_before_eol(values, offset, lines[line]);
    (line, offset - lines[line])
}

#[test]
fn offsets_and_positions_equal_the_reference() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..4000 {
        let text = random_text(&mut rng);
        let index = LineIndex::new(&text);
        for unit in [ColumnUnit::Utf8, ColumnUnit::Utf16] {
            let (values, starts) = units(&text, unit);
            for _ in 0..12 {
                let line = rng.below(index.line_count() + 2);
                let character = rng.below(14);
                let expected = starts[reference_offset_at(&values, line, character)];
                let at = LineCol {
                    line: u32::try_from(line).unwrap(),
                    col: u32::try_from(character).unwrap(),
                };
                let got = usize::from(index.offset(&text, at, unit));
                assert_eq!(got, expected, "offset of {at:?} ({unit:?}) in {text:?}");
            }
            for byte in (0..=text.len()).filter(|&byte| text.is_char_boundary(byte)) {
                let unit_offset = starts.iter().position(|&start| start == byte).unwrap();
                let (line, col) = reference_position_at(&values, unit_offset);
                let expected = LineCol {
                    line: u32::try_from(line).unwrap(),
                    col: u32::try_from(col).unwrap(),
                };
                let got = index.line_col(&text, TextSize::new(u32::try_from(byte).unwrap()), unit);
                assert_eq!(
                    got, expected,
                    "position of byte {byte} ({unit:?}) in {text:?}"
                );
            }
        }
    }
}
