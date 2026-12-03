use crate::doc_text::Text;

const TAB_SIZES: [usize; 7] = [2, 4, 6, 8, 3, 5, 7];

/// `guessIndentation` (utils/indentationGuesser.js).
pub(super) fn guess_indentation(text: Text<'_>, default: &str) -> String {
    let count = text.line_index().line_count().min(10_000);
    let mut tab_lines = 0;
    let mut space_lines = 0;
    let mut previous = &b""[..];
    let mut previous_indent = 0;
    let mut scores = [0; 9];
    for line in 1..=count {
        let content = text.line_with_break(line).unwrap_or(text.text()).as_bytes();
        let scanned = if text.line_length(u32::try_from(line).unwrap_or_default()) <= 65_536 {
            content
        } else {
            text.line_with_break(line - 1)
                .unwrap_or_default()
                .as_bytes()
        };
        let indent = scanned
            .iter()
            .take(content.len())
            .position(|ch| !matches!(ch, b' ' | b'\t'))
            .unwrap_or(scanned.len().min(content.len()));
        if indent == content.len() {
            continue;
        }
        let (spaces, tabs) = count_indent(&scanned[..indent]);
        tab_lines += usize::from(tabs > 0);
        space_lines += usize::from(tabs == 0 && spaces > 1);

        let (diff, aligned) = spaces_diff(previous, previous_indent, content, indent);
        if aligned && diff != default.len() {
            continue;
        }
        if let Some(score) = scores.get_mut(diff) {
            *score += 1;
        }
        previous = content;
        previous_indent = indent;
    }
    if tab_lines > space_lines {
        return "\t".to_owned();
    }

    let mut size = default.len();
    let mut best = 0;
    for guess in TAB_SIZES {
        if scores[guess] > best {
            size = guess;
            best = scores[guess];
        }
    }
    if size == 4 && scores[4] > 0 && scores[2] > 0 && 2 * scores[2] >= scores[4] {
        size = 2;
    }
    " ".repeat(size)
}

/// `spacesDiff` (utils/indentationGuesser.js).
fn spaces_diff(a: &[u8], a_len: usize, b: &[u8], b_len: usize) -> (usize, bool) {
    let common = a[..a_len]
        .iter()
        .zip(&b[..b_len])
        .take_while(|(a, b)| a == b)
        .count();
    let (a_spaces, a_tabs) = count_indent(&a[common..a_len]);
    let (b_spaces, b_tabs) = count_indent(&b[common..b_len]);
    if (a_spaces > 0 && a_tabs > 0) || (b_spaces > 0 && b_tabs > 0) {
        return (0, false);
    }
    let spaces = a_spaces.abs_diff(b_spaces);
    let tabs = a_tabs.abs_diff(b_tabs);
    if tabs == 0 {
        let aligned = spaces > 0
            && b_spaces > 0
            && a.get(b_spaces - 1) == Some(&b' ')
            && b.get(b_spaces).is_some_and(|&ch| ch != b' ')
            && a.last() == Some(&b',');
        (spaces, aligned)
    } else if spaces.is_multiple_of(tabs) {
        (spaces / tabs, false)
    } else {
        (0, false)
    }
}

fn count_indent(indent: &[u8]) -> (usize, usize) {
    indent.iter().fold((0, 0), |(spaces, tabs), &ch| {
        if ch == b' ' {
            (spaces + 1, tabs)
        } else {
            (spaces, tabs + 1)
        }
    })
}
