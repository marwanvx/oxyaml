//! Newline formatting from yls's `services/yamlOnTypeFormatting.ts`.

use std::cmp::Ordering;

use oxyaml_syntax::{ColumnUnit, LineCol, is_js_space, js_trim};
use thiserror::Error;

use crate::doc_text::{Document, Range, Text, TextEdit};

/// The indentation could not be represented as a string.
#[derive(Debug, Error)]
#[error("Invalid string length")]
pub struct InvalidStringLength;

/// The edit, if any, for typing a newline at the given position.
///
/// # Errors
/// Returns [`InvalidStringLength`] if the indentation exceeds the oracle's string limit
/// or allocation fails.
pub fn format_on_type(
    document: Document<'_>,
    position: LineCol,
    ch: &str,
    tab_size: u32,
) -> Result<Option<TextEdit>, InvalidStringLength> {
    if ch != "\n" {
        return Ok(None);
    }
    let Some(previous_line) = position.line.checked_sub(1) else {
        return Ok(None);
    };
    let text = Text::new(document);
    let previous = text
        .line_with_break(previous_line as usize)
        .unwrap_or(document.text);
    let trimmed_end = previous.trim_end_matches(is_js_space);
    if trimmed_end.ends_with(':') {
        let trimmed_start = previous.trim_start_matches(is_js_space);
        let leading = &previous[..previous.len() - trimmed_start.len()];
        let indent_levels = if trimmed_start.starts_with('-') { 2 } else { 1 };
        let expected = leading.chars().count() as u64 + u64::from(tab_size) * indent_levels;

        // Past EOF TextBuffer returns the entire document, which contains the colon above.
        let Some(current) = text.line_content(position.line) else {
            return Ok(None);
        };
        if !js_trim(current).is_empty() {
            return Ok(None);
        }
        // All JS whitespace is one UTF-16 unit per character.
        let current_len = current.chars().count();
        return match (current_len as u64).cmp(&expected) {
            Ordering::Equal => Ok(None),
            Ordering::Less => insert_spaces(position, expected - current_len as u64).map(Some),
            Ordering::Greater => {
                let excess =
                    current_len - usize::try_from(expected).map_err(|_| InvalidStringLength)?;
                let end = match document.unit {
                    ColumnUnit::Utf16 => excess,
                    ColumnUnit::Utf8 => current.chars().take(excess).map(char::len_utf8).sum(),
                };
                Ok(Some(TextEdit {
                    range: Range {
                        start: LineCol { col: 0, ..position },
                        end: LineCol {
                            col: u32::try_from(end).map_err(|_| InvalidStringLength)?,
                            ..position
                        },
                    },
                    new_text: String::new(),
                }))
            }
        };
    }
    if trimmed_end.ends_with('|') {
        return insert_spaces(position, u64::from(tab_size)).map(Some);
    }
    if previous.contains(" - ") {
        let continuation = if previous.contains(": ") { "  " } else { "- " };
        return Ok(Some(insert(position, continuation.to_owned())));
    }
    Ok(None)
}

fn insert_spaces(position: LineCol, count: u64) -> Result<TextEdit, InvalidStringLength> {
    // V8's maximum string length on the oracle's 64-bit Node build.
    const MAX_STRING_LENGTH: u64 = (1 << 29) - 24;
    if count > MAX_STRING_LENGTH {
        return Err(InvalidStringLength);
    }
    let count = usize::try_from(count).map_err(|_| InvalidStringLength)?;
    let mut spaces = String::new();
    spaces
        .try_reserve_exact(count)
        .map_err(|_| InvalidStringLength)?;
    spaces.extend(std::iter::repeat_n(' ', count));
    Ok(insert(position, spaces))
}

fn insert(position: LineCol, new_text: String) -> TextEdit {
    TextEdit {
        range: Range {
            start: position,
            end: position,
        },
        new_text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxyaml_syntax::LineIndex;

    fn format(text: &str, position: LineCol, ch: &str, unit: ColumnUnit) -> Option<TextEdit> {
        let line_index = LineIndex::new(text);
        let document = Document {
            text,
            line_index: &line_index,
            unit,
        };
        format_on_type(document, position, ch, 2).unwrap()
    }

    fn newline(text: &str, line: u32, col: u32) -> Option<TextEdit> {
        format(text, LineCol { line, col }, "\n", ColumnUnit::Utf16)
    }

    fn edit(line: u32, start: u32, end: u32, new_text: &str) -> TextEdit {
        TextEdit {
            range: Range {
                start: LineCol { line, col: start },
                end: LineCol { line, col: end },
            },
            new_text: new_text.into(),
        }
    }

    #[test]
    fn reacts_only_to_newline() {
        assert_eq!(
            format("foo:", LineCol { line: 1, col: 0 }, "\t", ColumnUnit::Utf16),
            None
        );
    }

    #[test]
    fn indents_mappings() {
        assert_eq!(newline("foo:\n", 1, 0), Some(edit(1, 0, 0, "  ")));
    }

    #[test]
    fn continues_scalar_sequence_items() {
        assert_eq!(
            newline("foo:\n  - some\n  ", 2, 2),
            Some(edit(2, 2, 2, "- "))
        );
    }

    #[test]
    fn indents_mappings_inside_sequences() {
        assert_eq!(
            newline("some:\n  - arr:\n  ", 2, 2),
            Some(edit(2, 2, 2, "    "))
        );
    }

    #[test]
    fn deletes_excess_spaces() {
        assert_eq!(newline("some:\n    ", 1, 0), Some(edit(1, 0, 2, "")));
    }

    #[test]
    fn indents_nested_mappings() {
        assert_eq!(
            newline("some:\n  BODY:\n  ", 2, 2),
            Some(edit(2, 2, 2, "  "))
        );
    }

    #[test]
    fn indents_nested_mappings_followed_by_content() {
        assert_eq!(
            newline("some:\n  BODY:\n  \n  foo: asdf", 2, 2),
            Some(edit(2, 2, 2, "  "))
        );
    }

    #[test]
    fn indents_nested_sequences() {
        assert_eq!(
            newline("some:\n  - BODY:\n  ", 2, 2),
            Some(edit(2, 2, 2, "    "))
        );
    }

    #[test]
    fn preserves_non_whitespace_on_the_current_line() {
        assert_eq!(newline("some:\n  foo", 1, 0), None);
    }

    #[test]
    fn indents_literal_block_scalars() {
        assert_eq!(newline("some: |\n", 1, 0), Some(edit(1, 0, 0, "  ")));
    }

    #[test]
    fn leaves_correct_indentation_alone() {
        assert_eq!(newline("some:\n  ", 1, 2), None);
    }

    #[test]
    fn aligns_the_next_key_in_a_sequence_item() {
        assert_eq!(
            newline("some:\n  - item: value\n  ", 2, 2),
            Some(edit(2, 2, 2, "  "))
        );
    }

    #[test]
    fn counts_js_whitespace_and_ignores_crlf() {
        let text = "---\r\nold: document\r\n---\r\nsome:\r\n\u{a0}  \r\n";
        assert_eq!(newline(text, 4, 0), Some(edit(4, 0, 1, "")));
        assert_eq!(
            format(text, LineCol { line: 4, col: 0 }, "\n", ColumnUnit::Utf8),
            Some(edit(4, 0, 2, ""))
        );
    }

    #[test]
    fn uses_the_document_as_previous_line_past_eof() {
        assert_eq!(newline("a:\n  - x: 1\n", 9, 0), Some(edit(9, 0, 0, "  ")));
    }
}
