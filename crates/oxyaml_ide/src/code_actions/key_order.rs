use std::cmp::Ordering;
use std::collections::HashSet;

use oxyaml_syntax::cst;

use super::cst_stringify::{Newline, Stringifier};
use crate::diagnostics::style::COLLATOR;

/// `getKeyOrderActions` in yls `services/yamlCodeActions.ts`: sort the CST and put each entry in its destination's slot.
pub(super) fn sort_map(
    node: &cst::Node<'_>,
    end: usize,
    stripped_starts: &mut HashSet<usize>,
) -> Option<String> {
    let (items, flow) = match node {
        cst::Node::BlockMap(block) => (&block.items, None),
        cst::Node::Flow(flow) => (&flow.items, Some(flow)),
        _ => return None,
    };
    let mut sorted: Vec<_> = items.iter().collect();
    if items.iter().all(|item| match &item.key {
        cst::Key::Node(node) => scalar_source(node).is_some(),
        _ => true,
    }) {
        sorted.sort_by(|left, right| compare_keys(&left.key, &right.key));
    } else {
        // With complex keys the JS comparator returns undefined (equal), even when their scalar
        // neighbors are unequal. Keep that comparator out of Rust's total-order sort.
        sort_complex_keys(&mut sorted);
    }
    let mut writer = Stringifier {
        output: String::new(),
        stripped_starts,
    };
    if let Some(flow) = flow {
        writer.output.push_str(flow.start.source);
    }
    for (item, original) in sorted.into_iter().zip(items) {
        // The destination start array is shared with the cached CST in yls.
        for token in original
            .start
            .iter()
            .take_while(|token| token.ty == cst::Ty::Newline)
        {
            writer.stripped_starts.insert(token.offset);
        }
        let newline = item
            .value
            .as_deref()
            .and_then(get_trailing_tokens)
            .and_then(|(target, tokens)| {
                let item_newline = tokens
                    .iter()
                    .position(|t| t.is_some_and(|t| t.ty == cst::Ty::Newline));
                let original_newline = original
                    .value
                    .as_deref()
                    .and_then(get_trailing_tokens)
                    .is_some_and(|(_, tokens)| {
                        tokens
                            .iter()
                            .flatten()
                            .any(|t| t.ty == cst::Ty::Newline && t.offset < end)
                    });
                match (original_newline, item_newline) {
                    (true, None) => Some(Newline::Append(target)),
                    (false, Some(index)) => Some(Newline::Remove(target, index)),
                    _ => None,
                }
            });
        writer.stringify_item(
            &original.start,
            &item.key,
            item.sep.as_deref(),
            item.value.as_deref(),
            newline,
            0,
        );
    }
    if let Some(flow) = flow {
        for token in &flow.end {
            writer.output.push_str(token.source);
        }
    }
    Some(writer.output)
}

/// The comparator in `getKeyOrderActions` in yls `services/yamlCodeActions.ts`.
fn compare_keys(left: &cst::Key<'_>, right: &cst::Key<'_>) -> Ordering {
    match (left, right) {
        (cst::Key::Node(left), cst::Key::Node(right)) => {
            match (scalar_source(left), scalar_source(right)) {
                (Some(left), Some(right)) => COLLATOR.compare(left, right),
                _ => Ordering::Equal,
            }
        }
        (cst::Key::Node(_), _) => Ordering::Greater,
        (_, cst::Key::Node(_)) => Ordering::Less,
        _ => Ordering::Equal,
    }
}

/// `CST.isScalar` in eemeli/yaml `src/parse/cst.ts`.
fn scalar_source<'tree>(node: &'tree cst::Node<'_>) -> Option<&'tree str> {
    match node {
        cst::Node::Scalar(scalar) if scalar.ty != cst::Ty::Alias => Some(scalar.source),
        cst::Node::BlockScalar(scalar) => Some(scalar.source),
        _ => None,
    }
}

fn sort_complex_keys(items: &mut [&cst::Item<'_>]) {
    let Some(pair) = items.first_chunk::<2>() else {
        return;
    };
    let descending = compare_keys(&pair[1].key, &pair[0].key).is_lt();
    let run = items
        .windows(2)
        .take_while(|pair| compare_keys(&pair[1].key, &pair[0].key).is_lt() == descending)
        .count()
        + 1;
    if descending {
        items[..run].reverse();
    }
    for index in run..items.len() {
        let item = items[index];
        let split =
            items[..index].partition_point(|left| !compare_keys(&item.key, &left.key).is_lt());
        items[split..=index].rotate_right(1);
    }
}

enum Trailing<'a, 'src> {
    Tokens(&'a [cst::Tok<'src>]),
    Props(&'a [cst::Prop<'src>]),
}

impl<'a, 'src> Trailing<'a, 'src> {
    fn iter(&self) -> impl Iterator<Item = Option<&'a cst::Tok<'src>>> {
        let (tokens, props): (&[_], &[_]) = match self {
            Self::Tokens(tokens) => (tokens, &[]),
            Self::Props(props) => (&[], props),
        };
        tokens
            .iter()
            .map(Some)
            .chain(props.iter().map(|prop| match prop {
                cst::Prop::Tok(token) => Some(token),
                cst::Prop::Node(_) => None,
            }))
    }
}

/// `_getTrailingTokens` in yls `services/yamlCodeActions.ts`.
fn get_trailing_tokens<'tree, 'src>(
    mut node: &'tree cst::Node<'src>,
) -> Option<(&'tree cst::Node<'src>, Trailing<'tree, 'src>)> {
    loop {
        match node {
            cst::Node::BlockScalar(scalar) => return Some((node, Trailing::Props(&scalar.props))),
            cst::Node::Scalar(scalar) if scalar.ty != cst::Ty::Alias => {
                return Some((
                    node,
                    Trailing::Tokens(scalar.end.as_deref().unwrap_or_default()),
                ));
            }
            cst::Node::Flow(flow) => return Some((node, Trailing::Tokens(&flow.end))),
            cst::Node::BlockMap(map) => node = map.items.last()?.value.as_deref()?,
            _ => return None,
        }
    }
}
