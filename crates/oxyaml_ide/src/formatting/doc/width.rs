use super::width_data::{EMOJI_EDGES, EMOJI_STATES, NARROW_EMOJI, WIDE, ZERO_WIDTH_MARK};

/// `getStringWidth` from Prettier's `utilities/get-string-width.js` in the bundle.
pub(super) fn get_string_width(mut text: &str) -> usize {
    if text.bytes().all(|byte| (0x20..=0x7f).contains(&byte)) {
        return text.len();
    }

    let mut width = 0;
    while let Some(character) = text.chars().next() {
        let length = match_emoji(text);
        if length > 0 {
            let is_narrow =
                length == character.len_utf8() && in_ranges(character.into(), NARROW_EMOJI);
            width += if is_narrow { 1 } else { 2 };
            text = &text[length..];
            continue;
        }

        let code_point = u32::from(character);
        if !matches!(code_point, 0..=31 | 127..=159) && !in_ranges(code_point, ZERO_WIDTH_MARK) {
            width += if in_ranges(code_point, WIDE) { 2 } else { 1 };
        }
        text = &text[character.len_utf8()..];
    }
    width
}

/// The ordered UTF-16 `emoji-regex/index.mjs` matcher bundled in Prettier.
fn match_emoji(text: &str) -> usize {
    let mut state = 0;
    let mut length = 0;
    for (offset, character) in text.char_indices() {
        for unit in character.encode_utf16(&mut [0; 2]) {
            let (start, end, _) = EMOJI_STATES[state];
            let edges = &EMOJI_EDGES[start..end];
            let index = edges.partition_point(|&(_, last, _)| last < *unit);
            match edges.get(index) {
                Some(&(first, _, next)) if first <= *unit => state = next,
                _ => return length,
            }
        }
        let (start, end, accept) = EMOJI_STATES[state];
        if accept {
            length = offset + character.len_utf8();
        }
        if start == end {
            break;
        }
    }
    length
}

/// Range lookup from the bundled `get-east-asian-width/utilities.js`.
fn in_ranges(code_point: u32, ranges: &[(u32, u32)]) -> bool {
    let index = ranges.partition_point(|&(_, last)| last < code_point);
    ranges
        .get(index)
        .is_some_and(|&(first, _)| first <= code_point)
}
