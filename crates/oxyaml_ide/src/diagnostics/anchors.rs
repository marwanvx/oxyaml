//! `services/validation/unused-anchors.js`: anchors nothing refers to and aliases without an anchor, both as
//! information hints.
//!
//! yls reads the anchor's own token from the CST (`srcToken`) of the node's parent, and that has quirks which are
//! reproduced here from the composed tree: see [`anchor_token`].

use std::collections::HashMap;

use oxyaml_syntax::{Anchor, Node, NodeKind, Pair, YamlDocument};

use super::positions::Positions;
use super::{Diagnostic, Range, SOURCE, Severity, Tag};
use crate::messages;

/// The JS exception yls's validator throws; `doValidation`'s catch swallows it.
pub(super) struct Thrown;

/// What `path[path.length - 1]` of yaml's `visit` is for a node.
#[derive(Clone, Copy)]
enum Parent<'a> {
    /// The document itself (no `srcToken`).
    Document,
    /// A pair; its `srcToken` is the CST collection item.
    Pair(&'a Pair),
    /// A block sequence; its `srcToken` is the block-seq token with its items.
    BlockSeq(&'a [Node]),
    /// A flow sequence; its `srcToken` is the flow-collection token.
    FlowSeq,
    /// A pair of a `!!pairs` or `!!omap` (rebuilt without a `srcToken` upstream).
    Other,
}

enum Entry<'a> {
    Anchored { node: &'a Node, parent: Parent<'a> },
    Alias { node: &'a Node, source: &'a str },
}

/// `UnusedAnchorsValidator.validate(document, yamlDoc)`.
pub(super) fn validate(
    document: &YamlDocument,
    text: &str,
    positions: &Positions<'_>,
) -> Result<Vec<Diagnostic>, Thrown> {
    let entries = visit(document);
    // `Alias.resolve`: the last anchored node before the alias in visit order with the alias's name.
    let mut latest: HashMap<&str, usize> = HashMap::new();
    let mut used = vec![false; entries.len()];
    let mut unresolved = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        match entry {
            Entry::Anchored { node, .. } => {
                if let Some(anchor) = &node.anchor {
                    latest.insert(&anchor.name, index);
                }
            }
            Entry::Alias { node, source } => match latest.get(source) {
                Some(&found) => used[found] = true,
                None => unresolved.push(*node),
            },
        }
    }

    let mut result = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let Entry::Anchored { node, parent } = entry else {
            continue;
        };
        if used[index] {
            continue;
        }
        if let Some(token) = anchor_token(*parent, node)? {
            let range = token.first_range;
            let source = text
                .get(range.start().into()..range.end().into())
                .unwrap_or("");
            result.push(hint(
                positions,
                usize::from(range.start()),
                usize::from(range.end()),
                messages::unused_anchor(source),
            ));
        }
    }
    for node in unresolved {
        let NodeKind::Alias(alias) = &node.kind else {
            continue;
        };
        result.push(hint(
            positions,
            node.range.start.into(),
            node.range.value_end.into(),
            messages::unresolved_alias(&alias.source),
        ));
    }
    Ok(result)
}

fn hint(positions: &Positions<'_>, start: usize, end: usize, message: String) -> Diagnostic {
    Diagnostic {
        range: Range {
            start: positions.position_at(start),
            end: positions.position_at(end),
        },
        message,
        severity: Severity::Information,
        code: 0,
        source: SOURCE.into(),
        tags: vec![Tag::Unnecessary],
        related: None,
        data: None,
    }
}

/// An empty node the composer made up (`composeEmptyNode`): it has no `srcToken`.
fn is_empty_node(node: &Node) -> bool {
    node.as_scalar().is_some() && node.range.start == node.range.value_end
}

/// `getAnchorNode(parent, node)`: the anchor token yls reports for an unused anchor of `node`.
///
/// * A pair: the first anchor of the collection item, which is the key's before the value's, so an anchored value
///   whose key is anchored too is reported at the key's anchor.
/// * A block sequence: the item whose value is the node. A node without a `srcToken` (an empty item) compares equal
///   to the first item without a value, so the first empty item that has an anchor is reported.
/// * A flow sequence: yls iterates the flow-collection token's `start`, which is one token, not an array: it throws.
/// * The document, and pairs of `!!pairs`: no `srcToken`, nothing is reported.
fn anchor_token<'a>(parent: Parent<'a>, node: &'a Node) -> Result<Option<&'a Anchor>, Thrown> {
    match parent {
        Parent::Document | Parent::Other => Ok(None),
        Parent::Pair(pair) => Ok(pair
            .key
            .anchor
            .as_ref()
            .or_else(|| pair.value.as_ref().and_then(|value| value.anchor.as_ref()))),
        Parent::BlockSeq(items) => {
            if is_empty_node(node) {
                Ok(items
                    .iter()
                    .find(|item| is_empty_node(item) && item.anchor.is_some())
                    .and_then(|item| item.anchor.as_ref()))
            } else {
                Ok(node.anchor.as_ref())
            }
        }
        Parent::FlowSeq => Err(Thrown),
    }
}

/// yaml's `visit` over the document: nodes (not pairs) in pre-order, a pair's key before its value. Keeps what the
/// validator looks at: nodes with an anchor, and aliases.
fn visit(document: &YamlDocument) -> Vec<Entry<'_>> {
    let mut entries = Vec::new();
    let mut work: Vec<(&Node, Parent<'_>)> = Vec::new();
    if let Some(root) = &document.contents {
        work.push((root, Parent::Document));
    }
    while let Some((node, parent)) = work.pop() {
        match &node.kind {
            NodeKind::Alias(alias) => entries.push(Entry::Alias {
                node,
                source: &alias.source,
            }),
            kind => {
                if node.anchor.as_ref().is_some_and(|a| !a.name.is_empty()) {
                    entries.push(Entry::Anchored { node, parent });
                }
                match kind {
                    NodeKind::Map(map) => push_pairs(&mut work, &map.items, false),
                    NodeKind::PairSeq(seq) => push_pairs(&mut work, &seq.items, true),
                    NodeKind::Seq(seq) => {
                        let child_parent = if seq.flow {
                            Parent::FlowSeq
                        } else {
                            Parent::BlockSeq(&seq.items)
                        };
                        work.extend(seq.items.iter().rev().map(|item| (item, child_parent)));
                    }
                    NodeKind::Scalar(_) | NodeKind::Alias(_) => {}
                }
            }
        }
    }
    entries
}

/// Pushes the key and value of every pair so that they pop in order (the first pair's key first).
fn push_pairs<'a>(work: &mut Vec<(&'a Node, Parent<'a>)>, pairs: &'a [Pair], in_pairs_seq: bool) {
    for pair in pairs.iter().rev() {
        let parent = if in_pairs_seq {
            Parent::Other
        } else {
            Parent::Pair(pair)
        };
        if let Some(value) = &pair.value {
            work.push((value, parent));
        }
        work.push((&pair.key, parent));
    }
}

#[cfg(test)]
mod tests {
    use oxyaml_syntax::{ColumnUnit, LineIndex, ParseOptions, parse};

    use super::super::Document;
    use super::*;

    fn run(text: &str) -> Vec<String> {
        let index = LineIndex::new(text);
        let document = Document {
            text,
            line_index: &index,
            unit: ColumnUnit::Utf16,
        };
        let positions = Positions::new(document, text);
        let file = parse(text, &ParseOptions::default());
        let mut out = Vec::new();
        for d in &file.documents {
            match validate(d, text, &positions) {
                Ok(diagnostics) => out.extend(diagnostics.iter().map(|d| {
                    format!(
                        "{}:{}-{}:{} {}",
                        d.range.start.line,
                        d.range.start.col,
                        d.range.end.line,
                        d.range.end.col,
                        d.message
                    )
                })),
                Err(Thrown) => out.push("throw".to_owned()),
            }
        }
        out
    }

    #[test]
    fn used_anchor_is_quiet_and_alias_before_anchor_is_unresolved() {
        assert_eq!(run("a: &x 1\nb: *x\n"), Vec::<String>::new());
        assert_eq!(
            run("b: *x\na: &x 1\n"),
            [
                "1:3-1:5 Unused anchor \"&x\"",
                "0:3-0:5 Unresolved alias \"*x\""
            ]
        );
    }

    #[test]
    fn the_last_anchor_before_the_alias_is_the_one_used() {
        assert_eq!(
            run("- &x 1\n- &x 2\n- *x\n"),
            ["0:2-0:4 Unused anchor \"&x\""]
        );
    }

    #[test]
    fn an_anchored_value_with_an_anchored_key_is_reported_at_the_key() {
        assert_eq!(
            run("&k key: &v val\n"),
            [
                "0:0-0:2 Unused anchor \"&k\"",
                "0:0-0:2 Unused anchor \"&k\""
            ]
        );
    }

    #[test]
    fn an_unused_anchor_in_a_flow_sequence_throws() {
        assert_eq!(run("a: [&x 1, 2]\n"), ["throw"]);
        assert_eq!(run("a: [&x 1, *x]\n"), Vec::<String>::new());
    }

    #[test]
    fn the_root_node_anchor_has_no_source_token() {
        assert_eq!(run("&r a: 1\n").len(), 1);
        assert_eq!(run("--- &r\na: 1\n"), Vec::<String>::new());
    }
}
