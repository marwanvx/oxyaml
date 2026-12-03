/// `getTrailingIndentionLength` from Prettier's `document/printer/trim-indentation.js`.
fn get_trailing_indention_length(text: &str) -> usize {
    text.bytes()
        .rev()
        .take_while(|byte| matches!(byte, b' ' | b'\t'))
        .count()
}

/// `trimIndentation` from Prettier's `document/printer/trim-indentation.js`.
pub(super) fn trim_indentation(text: &mut String) -> usize {
    let length = get_trailing_indention_length(text);
    text.truncate(text.len() - length);
    length
}
