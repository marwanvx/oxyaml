use std::borrow::Cow;
use std::collections::HashSet;

use oxyaml_syntax::{JsString, is_js_space, js_trim};

use super::FormatOptions;
use super::ast::{Ast, BlockValue, Chomping, Node, NodeId, NodeKind};
use super::options::ProseWrap;
use super::path::AstPath;

/// `isPreviousLineEmpty` from Prettier's `utilities/is-previous-line-empty.js`.
pub(super) fn is_previous_line_empty(text: &str, start_byte: usize) -> bool {
    let Some(before) = text.get(..start_byte) else {
        return false;
    };
    let before = before.trim_end_matches([' ', '\t']);
    let Some(before) = before.strip_suffix(['\n', '\r', '\u{2028}', '\u{2029}']) else {
        return false;
    };
    let before = before.trim_end_matches([' ', '\t']);
    before.ends_with(['\n', '\r', '\u{2028}', '\u{2029}'])
}

/// `isNextLineEmpty` from Prettier's `language-yaml/utilities.js`.
pub(super) fn is_next_line_empty(node: &Node, text: &str) -> bool {
    let end_byte = node.position.end.byte;
    let Some(rest) = text.get(end_byte..) else {
        return false;
    };
    let mut newline_count = usize::from(
        end_byte > 0
            && text
                .get(..end_byte)
                .is_some_and(|prefix| prefix.ends_with('\n')),
    );
    for ch in rest.chars() {
        if ch == '\n' {
            newline_count += 1;
        }
        if newline_count == 1 && !is_js_space(ch) {
            return false;
        }
        if newline_count == 2 {
            return true;
        }
    }
    false
}

/// `getLastDescendantNode` from Prettier's `language-yaml/utilities.js`.
pub(super) fn get_last_descendant_node<'a>(ast: &'a Ast, mut node: &'a Node) -> &'a Node {
    let mut visited = HashSet::new();
    while let Some(&last_id) = node.children.last() {
        if !visited.insert(last_id) {
            break;
        }
        let Some(child) = ast.get(last_id) else {
            break;
        };
        node = child;
    }
    node
}

/// `isPrettierIgnore` from Prettier's `language-yaml/utilities.js`.
pub(super) fn is_prettier_ignore(ast: &Ast, comment_id: NodeId) -> bool {
    let Some(comment) = ast.get(comment_id) else {
        return false;
    };
    matches!(&comment.kind, NodeKind::Comment(value) if js_trim(value) == "prettier-ignore")
}

/// `hasPrettierIgnore` from Prettier's `language-yaml/utilities.js`.
pub(super) fn has_prettier_ignore(path: &AstPath<'_>) -> bool {
    let Some(node) = path.node() else {
        return false;
    };
    if matches!(node.kind, NodeKind::DocumentBody) {
        let Some(head) = path
            .parent()
            .and_then(|parent| parent.children.first().copied())
            .and_then(|id| path.get(id))
        else {
            return false;
        };
        return head
            .end_comments
            .last()
            .is_some_and(|&id| is_prettier_ignore(path.ast, id));
    }
    node.leading_comments
        .last()
        .is_some_and(|&id| is_prettier_ignore(path.ast, id))
}

/// `isEmptyNode` from Prettier's `language-yaml/utilities.js`.
pub(super) fn is_empty_node(node: &Node) -> bool {
    node.children.is_empty() && !has_comments(node)
}

/// `hasComments` from Prettier's `language-yaml/utilities.js`.
pub(super) fn has_comments(node: &Node) -> bool {
    has_leading_comments(node)
        || has_middle_comments(node)
        || has_indicator_comment(node)
        || has_trailing_comment(node)
        || has_end_comments(node)
}

/// `hasLeadingComments` from Prettier's `language-yaml/utilities.js`.
pub(super) fn has_leading_comments(node: &Node) -> bool {
    !node.leading_comments.is_empty()
}

/// `hasMiddleComments` from Prettier's `language-yaml/utilities.js`.
pub(super) fn has_middle_comments(node: &Node) -> bool {
    node.content
        .as_ref()
        .is_some_and(|content| !content.middle_comments.is_empty())
}

/// `hasIndicatorComment` from Prettier's `language-yaml/utilities.js`.
pub(super) fn has_indicator_comment(node: &Node) -> bool {
    node.indicator_comment.is_some()
}

/// `hasTrailingComment` from Prettier's `language-yaml/utilities.js`.
pub(super) fn has_trailing_comment(node: &Node) -> bool {
    node.trailing_comment.is_some()
}

/// `hasEndComments` from Prettier's `language-yaml/utilities.js`.
pub(super) fn has_end_comments(node: &Node) -> bool {
    !node.end_comments.is_empty()
}

/// `splitWithSingleSpace` (`text.split(/(?<!^| ) (?! |$)/)`) from Prettier's `language-yaml/utilities.js`.
fn split_with_single_space(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, &byte) in bytes.iter().enumerate() {
        if byte == b' '
            && i > 0
            && bytes[i - 1] != b' '
            && i + 1 < bytes.len()
            && bytes[i + 1] != b' '
        {
            parts.push(&text[start..i]);
            start = i + 1;
        }
    }
    parts.push(&text[start..]);
    parts
}

/// `getFlowScalarLineContents` from Prettier's `language-yaml/utilities.js`.
pub(super) fn get_flow_scalar_line_contents<'a>(
    node_kind: &NodeKind,
    content: &'a str,
    options: &FormatOptions,
) -> Vec<Vec<Cow<'a, str>>> {
    let raw_lines: Vec<&str> = content.split('\n').collect();
    let last_index = raw_lines.len().saturating_sub(1);
    let raw_line_contents: Vec<&str> = raw_lines
        .into_iter()
        .enumerate()
        .map(|(index, line_content)| {
            if index == 0 && index == last_index {
                line_content
            } else if index != 0 && index != last_index {
                js_trim(line_content)
            } else if index == 0 {
                line_content.trim_end_matches(is_js_space)
            } else {
                line_content.trim_start_matches(is_js_space)
            }
        })
        .collect();

    if options.prose_wrap == ProseWrap::Preserve {
        return raw_line_contents
            .into_iter()
            .map(|line_content| {
                if line_content.is_empty() {
                    Vec::new()
                } else {
                    vec![Cow::Borrowed(line_content)]
                }
            })
            .collect();
    }

    let is_double_quoted = matches!(node_kind, NodeKind::QuoteDouble(_));
    let mut lines: Vec<Vec<&str>> = Vec::new();
    for (index, &line) in raw_line_contents.iter().enumerate() {
        let words = split_with_single_space(line);
        let trailing_backslash = is_double_quoted
            && lines
                .last()
                .and_then(|prev| prev.last())
                .is_some_and(|word| word.ends_with('\\'));
        if index > 0
            && !raw_line_contents[index - 1].is_empty()
            && !words.is_empty()
            && !trailing_backslash
        {
            if let Some(prev) = lines.last_mut() {
                prev.extend(words);
            }
        } else {
            lines.push(words);
        }
    }

    if options.prose_wrap == ProseWrap::Never {
        lines
            .into_iter()
            .map(|words| vec![Cow::Owned(words.join(" "))])
            .collect()
    } else {
        lines
            .into_iter()
            .map(|words| words.into_iter().map(Cow::Borrowed).collect())
            .collect()
    }
}

/// `getBlockValueLineContents` from Prettier's `language-yaml/utilities.js`.
pub(super) fn get_block_value_line_contents<'a>(
    node: &Node,
    block: &BlockValue,
    parent_indent: usize,
    is_last_descendant: bool,
    original_text: &'a str,
    options: &FormatOptions,
) -> Vec<Vec<Cow<'a, str>>> {
    let content = if node.position.start.line == node.position.end.line {
        ""
    } else {
        original_text
            .get(node.position.start.byte..node.position.end.byte)
            .and_then(|slice| slice.split_once('\n').map(|(_, rest)| rest))
            .unwrap_or("")
    };

    if content.is_empty() {
        return Vec::new();
    }

    let leading_space_count = if let Some(indent) = block.indent {
        usize::from(indent).saturating_sub(1) + parent_indent
    } else {
        content
            .split('\n')
            .find_map(|line| {
                let spaces = line.bytes().take_while(|&b| b == b' ').count();
                let next = line.as_bytes().get(spaces).copied()?;
                (next != b'\r').then_some(spaces)
            })
            .unwrap_or(usize::MAX)
    };

    let raw_line_contents: Vec<&str> = content
        .split('\n')
        .map(|line_content| slice_from_utf16(line_content, leading_space_count))
        .collect();

    if options.prose_wrap == ProseWrap::Preserve || matches!(node.kind, NodeKind::BlockLiteral(_)) {
        let line_contents = raw_line_contents
            .into_iter()
            .map(|line_content| {
                if line_content.is_empty() {
                    Vec::new()
                } else {
                    vec![Cow::Borrowed(line_content)]
                }
            })
            .collect();
        return remove_unnecessary_trailing_newlines(
            line_contents,
            content,
            block.chomping,
            is_last_descendant,
        );
    }

    let mut lines: Vec<Vec<String>> = Vec::new();
    for (index, &line) in raw_line_contents.iter().enumerate() {
        let words = split_with_single_space(line);
        // Upstream checks `/^\s|\s$/.test(lines.at(-1))` where `lines.at(-1)` is `string[]`,
        // which JS coerces via `Array.prototype.join(",")`.
        let prev_has_edge_space = lines.last().is_some_and(|prev| {
            prev.first()
                .is_some_and(|first| first.starts_with(is_js_space))
                || prev.last().is_some_and(|last| last.ends_with(is_js_space))
        });
        if index > 0
            && !words.is_empty()
            && !raw_line_contents[index - 1].is_empty()
            && !words[0].starts_with(is_js_space)
            && !prev_has_edge_space
        {
            if let Some(prev) = lines.last_mut() {
                prev.extend(words.into_iter().map(str::to_owned));
            }
        } else {
            lines.push(words.into_iter().map(str::to_owned).collect());
        }
    }

    let mut lines: Vec<Vec<Cow<'a, str>>> = lines
        .into_iter()
        .map(|original_words| {
            let mut words: Vec<String> = Vec::new();
            for word in original_words {
                if let Some(last) = words.last_mut()
                    && last.ends_with(is_js_space)
                {
                    last.push(' ');
                    last.push_str(&word);
                } else {
                    words.push(word);
                }
            }
            words.into_iter().map(Cow::Owned).collect()
        })
        .collect();

    if options.prose_wrap == ProseWrap::Never {
        lines = lines
            .into_iter()
            .map(|words| {
                if words.is_empty() {
                    words
                } else {
                    let joined: Vec<&str> = words.iter().map(AsRef::as_ref).collect();
                    vec![Cow::Owned(joined.join(" "))]
                }
            })
            .collect();
    }

    remove_unnecessary_trailing_newlines(lines, content, block.chomping, is_last_descendant)
}

fn slice_from_utf16(text: &str, utf16_offset: usize) -> &str {
    if utf16_offset == usize::MAX {
        return "";
    }
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if units >= utf16_offset {
            return &text[byte..];
        }
        units += ch.len_utf16();
    }
    ""
}

/// `removeUnnecessaryTrailingNewlines` in Prettier's `language-yaml/utilities.js`.
fn remove_unnecessary_trailing_newlines<'a>(
    mut line_contents: Vec<Vec<Cow<'a, str>>>,
    content: &str,
    chomping: Chomping,
    is_last_descendant: bool,
) -> Vec<Vec<Cow<'a, str>>> {
    if chomping == Chomping::Keep {
        if content.ends_with('\n') && line_contents.last().is_some_and(Vec::is_empty) {
            line_contents.pop();
        }
        return line_contents;
    }

    let trailing_newline_count = line_contents
        .iter()
        .rev()
        .take_while(|line| line.is_empty())
        .count();

    if trailing_newline_count == 0 {
        return line_contents;
    }
    let drop_count = if trailing_newline_count >= 2 && !is_last_descendant {
        trailing_newline_count - 1
    } else {
        trailing_newline_count
    };
    line_contents.truncate(line_contents.len().saturating_sub(drop_count));
    line_contents
}

/// `hasTrailingContentWhitespace` from Prettier's `language-yaml/utilities.js`.
pub(super) fn has_trailing_content_whitespace(block: &BlockValue) -> bool {
    match &block.value {
        JsString::Valid(s) => s.trim_end_matches('\n').ends_with([' ', '\t']),
        JsString::Lone(units) => {
            let trimmed = match units.iter().rposition(|&u| u != u16::from(b'\n')) {
                Some(idx) => &units[..=idx],
                None => &[],
            };
            trimmed
                .last()
                .is_some_and(|&u| u == u16::from(b' ') || u == u16::from(b'\t'))
        }
    }
}

/// `endsWithBlockWithTrailingWhitespace` from Prettier's `language-yaml/utilities.js`.
pub(super) fn ends_with_block_with_trailing_whitespace(ast: &Ast, node: &Node) -> bool {
    let last_descendant_node = get_last_descendant_node(ast, node);
    matches!(
        &last_descendant_node.kind,
        NodeKind::BlockLiteral(block) | NodeKind::BlockFolded(block)
            if has_trailing_content_whitespace(block)
    )
}

/// `isInlineNode` from Prettier's `language-yaml/utilities.js`.
pub(super) fn is_inline_node(node: Option<&Node>) -> bool {
    let Some(node) = node else {
        return true;
    };
    matches!(
        node.kind,
        NodeKind::Plain(_)
            | NodeKind::QuoteDouble(_)
            | NodeKind::QuoteSingle(_)
            | NodeKind::Alias(_)
            | NodeKind::FlowMapping
            | NodeKind::FlowSequence
    )
}

/// `JsString` check for single-byte ASCII char without lossy allocation.
pub(super) fn js_string_contains_ascii(value: &JsString, ch: u8) -> bool {
    match value {
        JsString::Valid(s) => s.as_bytes().contains(&ch),
        JsString::Lone(units) => units.contains(&u16::from(ch)),
    }
}
