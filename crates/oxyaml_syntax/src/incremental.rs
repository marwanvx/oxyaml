//! Reparse a document between verified stream boundaries and preserve the other trees.

use std::ops::Range;
use std::sync::Arc;

use crate::ast::is_last_line_empty;
use crate::nodes::FlowTokenState;
use crate::{
    Directives, Node, NodeKind, NodeRange, Pair, ParseOptions, ParsedFile, ScalarStyle, TextRange,
    TextSize, YamlDocument, parse_with, parse_with_lines,
};

/// Parse one byte-range replacement, reusing documents from the previous revision when possible.
/// `previous` must come from parsing `old_text` with these options and its own text as the line
/// counter input. Both texts must describe revisions separated by the given edit.
#[must_use]
pub fn parse_edited(
    previous: Arc<ParsedFile>,
    old_text: &str,
    text: &str,
    options: &ParseOptions,
    edit: Range<usize>,
) -> ParsedFile {
    try_reparse(previous, old_text, text, options, edit)
        .unwrap_or_else(|| parse_with(text, options, Some(text)))
}

fn try_reparse(
    previous: Arc<ParsedFile>,
    old_text: &str,
    text: &str,
    options: &ParseOptions,
    edit: Range<usize>,
) -> Option<ParsedFile> {
    let docs = &previous.documents;
    if docs.len() < 2 || is_last_line_empty(old_text) != is_last_line_empty(text) {
        return None;
    }
    let i = docs
        .partition_point(|doc| usize::from(doc.range.start) < edit.start)
        .checked_sub(1)?;
    let old = &docs[i];
    let start = usize::from(old.range.start);
    let next = docs.get(i + 1);
    let end = next.map_or(old_text.len(), |doc| usize::from(doc.range.start));
    if edit.end >= end
        || edit.start > edit.end
        || usize::from(old.range.end) != end
        || !clean(old)
        || crosses_token(old, &edit)
    {
        return None;
    }

    // A bare explicit marker resets the lexer's document state. Adjacent ranges exclude
    // stream-level prelude text, and default directives exclude inherited YAML 1.1 state.
    let mut directives = Directives::new(options.version);
    directives.doc_start = old.directives.doc_start;
    if old.directives != directives
        || (i == 0 && start != 0)
        || (i != 0 && (docs[i - 1].range.end != old.range.start || !directives.doc_start))
    {
        return None;
    }
    let original = old_text.get(start..end)?;
    let opening = if directives.doc_start {
        bare_marker_len(original)?
    } else {
        0
    };
    if edit.start < start + opening || !isolated_body(original.get(opening..)?) {
        return None;
    }

    // Recovery from an earlier unclosed quote can depend on a quote beyond any intervening markers.
    if docs[..i]
        .iter()
        .any(|doc| !doc.errors.is_empty() || !doc.warnings.is_empty())
    {
        return None;
    }

    let delta =
        i64::from(u32::try_from(text.len()).ok()?) - i64::from(u32::try_from(old_text.len()).ok()?);
    let new_end = end.checked_add_signed(isize::try_from(delta).ok()?)?;
    let new_edit_end = edit.end.checked_add_signed(isize::try_from(delta).ok()?)?;
    let body = text.get(start..new_end)?;
    if new_edit_end < edit.start || !isolated_body(body.get(opening..)?) {
        return None;
    }
    if old_text.get(..edit.start)? != text.get(..edit.start)?
        || old_text.get(edit.end..)? != text.get(new_edit_end..)?
    {
        return None;
    }

    // Include the real next marker so EOF cannot change how the parser closes the document.
    // The marker must open a new, empty document and receive no inter-document trivia.
    let lookahead = if next.is_some() {
        if !body.ends_with('\n') {
            return None;
        }
        bare_marker_len(text.get(new_end..)?)?
    } else {
        0
    };
    let section = text.get(start..new_end.checked_add(lookahead)?)?;
    let mut reparsed = parse_with_lines(section, options, !is_last_line_empty(text)).documents;
    if lookahead != 0 {
        let marker = reparsed.pop()?;
        if usize::from(marker.range.start) != body.len()
            || !marker.directives.doc_start
            || !clean(&marker)
            || marker.comment.is_some()
        {
            return None;
        }
    }
    let [mut changed]: [_; 1] = reparsed.try_into().ok()?;
    if changed.range.start != TextSize::new(0)
        || usize::from(changed.range.end) != body.len()
        || changed.directives != directives
        || !clean(&changed)
        || crosses_token(&changed, &(edit.start - start..new_edit_end - start))
    {
        return None;
    }

    let mut documents = Arc::unwrap_or_clone(previous).documents;
    if start != 0 {
        shift(Arc::make_mut(&mut changed), i64::try_from(start).ok()?);
    }
    documents[i] = changed;
    if delta != 0 {
        for doc in &mut documents[i + 1..] {
            shift(Arc::make_mut(doc), delta);
        }
    }
    Some(ParsedFile { documents })
}

fn bare_marker_len(text: &str) -> Option<usize> {
    if text.starts_with("---\n") {
        Some(4)
    } else if text.starts_with("---\r\n") {
        Some(5)
    } else {
        None
    }
}

fn isolated_body(text: &str) -> bool {
    !text.contains('\u{feff}')
        && text.split_inclusive('\n').all(|line| {
            let line = line.strip_suffix("\r\n").unwrap_or(line);
            let first = line.trim_start_matches([' ', '\t']);
            !["---", "...", "%"]
                .iter()
                .any(|prefix| first.starts_with(prefix))
                && !line
                    .bytes()
                    .any(|b| b < b' ' && !matches!(b, b'\t' | b'\n'))
        })
}

fn clean(doc: &YamlDocument) -> bool {
    doc.errors.is_empty()
        && doc.warnings.is_empty()
        && doc.header_comments.is_empty()
        && doc.comment_before.is_none()
        && !doc.ast.levels_exceeded()
}

fn crosses_token(doc: &YamlDocument, edit: &Range<usize>) -> bool {
    let mut nodes: Vec<_> = doc.contents.iter().collect();
    while let Some(node) = nodes.pop() {
        if usize::from(node.range.start) > edit.end || usize::from(node.range.end) <= edit.start {
            continue;
        }
        if node.is_flow()
            || node.as_scalar().is_some_and(|scalar| {
                matches!(
                    scalar.style,
                    Some(ScalarStyle::BlockLiteral | ScalarStyle::BlockFolded)
                )
            })
        {
            return true;
        }
        match &node.kind {
            NodeKind::Map(map) => nodes.extend(pair_nodes(&map.items)),
            NodeKind::PairSeq(seq) => nodes.extend(pair_nodes(&seq.items)),
            NodeKind::Seq(seq) => nodes.extend(&seq.items),
            NodeKind::Scalar(_) | NodeKind::Alias(_) => {}
        }
    }
    false
}

fn pair_nodes(pairs: &[Pair]) -> impl Iterator<Item = &Node> {
    pairs
        .iter()
        .flat_map(|pair| std::iter::once(&pair.key).chain(&pair.value))
}

fn shift(doc: &mut YamlDocument, delta: i64) {
    fn at(offset: TextSize, delta: i64) -> TextSize {
        let value = i64::from(u32::from(offset)) + delta;
        TextSize::new(u32::try_from(value.clamp(0, i64::from(u32::MAX))).unwrap_or_default())
    }
    fn range(span: TextRange, delta: i64) -> TextRange {
        TextRange::new(at(span.start(), delta), at(span.end(), delta))
    }
    fn node_range(span: &mut NodeRange, delta: i64) {
        span.start = at(span.start, delta);
        span.value_end = at(span.value_end, delta);
        span.end = at(span.end, delta);
    }
    fn pair_nodes_mut(pairs: &mut [Pair]) -> impl Iterator<Item = &mut Node> {
        pairs
            .iter_mut()
            .flat_map(|pair| std::iter::once(&mut pair.key).chain(&mut pair.value))
    }

    node_range(&mut doc.range, delta);
    for error in doc.errors.iter_mut().chain(&mut doc.warnings) {
        error.range = range(error.range, delta);
    }
    for id in doc.ast.ids() {
        let node = doc.ast.node_mut(id);
        node.offset = at(node.offset, delta);
    }
    let mut nodes: Vec<_> = doc.contents.iter_mut().collect();
    while let Some(node) = nodes.pop() {
        node_range(&mut node.range, delta);
        if let Some(anchor) = &mut node.anchor {
            anchor.range = range(anchor.range, delta);
            anchor.first_range = range(anchor.first_range, delta);
        }
        let (state, end) = match &mut node.kind {
            NodeKind::Map(map) => {
                nodes.extend(pair_nodes_mut(&mut map.items));
                (map.flow_token_state, &mut map.flow_end)
            }
            NodeKind::PairSeq(seq) => {
                nodes.extend(pair_nodes_mut(&mut seq.items));
                (seq.flow_token_state, &mut seq.flow_end)
            }
            NodeKind::Seq(seq) => {
                nodes.extend(&mut seq.items);
                (seq.flow_token_state, &mut seq.flow_end)
            }
            NodeKind::Scalar(_) | NodeKind::Alias(_) => continue,
        };
        if state == FlowTokenState::End {
            *end = at(*end, delta);
        }
    }
}
