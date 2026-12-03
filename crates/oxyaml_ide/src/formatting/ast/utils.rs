use oxyaml_syntax::cst::{Tok, Ty};

use super::context::Context;
use super::{Ast, NodeId, Point};

/// yaml-unist-parser's `cst.ts` token iterator.
pub(super) fn tokens<'a, 't>(tokens: &'a [Tok<'t>]) -> impl Iterator<Item = &'a Tok<'t>> {
    tokens
        .iter()
        .filter(|token| !matches!(token.ty, Ty::Space | Ty::Newline))
}

/// yaml-unist-parser's `cst.ts` content property guard.
pub(super) fn maybe_content_property_token(token: &Tok<'_>) -> bool {
    matches!(token.ty, Ty::Comment | Ty::Anchor | Ty::Tag)
}

/// yaml-unist-parser's `utils/extract-comments.ts`.
pub(super) fn extract_comments<'a, 't>(
    input: &'a [Tok<'t>],
    context: &mut Context<'_>,
) -> Vec<&'a Tok<'t>> {
    let mut rest = Vec::new();
    for token in tokens(input) {
        if token.ty == Ty::Comment {
            context.transform_comment(token);
        } else {
            rest.push(token);
        }
    }
    rest
}

/// yaml-unist-parser's `utils/find-char-index.ts`.
pub(super) fn find_char_index(
    text: &str,
    from: usize,
    matches: impl Fn(char) -> bool,
) -> Option<usize> {
    text.get(from..)?
        .char_indices()
        .find(|&(_, ch)| matches(ch))
        .map(|(index, _)| from + index)
}

/// yaml-unist-parser's `utils/find-last-char-index.ts`, returning the byte after the matching character.
pub(super) fn find_last_char_index(
    text: &str,
    before: usize,
    matches: impl Fn(char) -> bool,
) -> Option<usize> {
    text.get(..before)?
        .char_indices()
        .rev()
        .find(|&(_, ch)| matches(ch))
        .map(|(index, ch)| index + ch.len_utf8())
}

/// yaml-unist-parser's `utils/get-last.ts`.
pub(super) fn get_last<T>(values: &[T]) -> Option<&T> {
    values.last()
}

/// yaml-unist-parser's `utils/get-point-text.ts`.
pub(super) fn get_point_text(point: Point) -> String {
    format!("{}:{}", point.line, point.column)
}

/// yaml-unist-parser's `utils/create-updater.ts`.
pub fn create_updater<'a, T, U: Copy + 'a>(
    host: &'a mut T,
    getter: impl FnOnce(&T) -> U,
    mut setter: impl FnMut(&mut T, U) + 'a,
    mut should_update: impl FnMut(U, U) -> bool + 'a,
) -> impl FnMut(U) + 'a {
    let mut reduced = getter(host);
    move |value| {
        if should_update(reduced, value) {
            reduced = value;
            setter(host, value);
        }
    }
}

/// yaml-unist-parser's `utils/define-parents.ts`, using arena identities for back-references.
pub fn define_parents(ast: &mut Ast, node: NodeId, parent: Option<NodeId>) {
    let mut pending = vec![(node, parent)];
    let mut visited = vec![false; ast.nodes.len()];
    while let Some((id, parent)) = pending.pop() {
        let Some(seen) = visited.get_mut(id.0) else {
            continue;
        };
        if std::mem::replace(seen, true) {
            continue;
        }
        let Some(node) = ast.get_mut(id) else {
            continue;
        };
        let parent_of = |child| (child, Some(id));
        pending.extend(node.end_comments.iter().copied().rev().map(parent_of));
        pending.extend(node.trailing_comment.map(parent_of));
        pending.extend(node.indicator_comment.map(parent_of));
        if let Some(content) = &node.content {
            pending.extend(content.middle_comments.iter().copied().rev().map(parent_of));
        }
        pending.extend(node.leading_comments.iter().copied().rev().map(parent_of));
        if let Some(content) = &node.content {
            pending.extend(content.tag.map(parent_of));
            pending.extend(content.anchor.map(parent_of));
        }
        pending.extend(node.children.iter().copied().rev().map(parent_of));
        node.parent = parent;
    }
}
