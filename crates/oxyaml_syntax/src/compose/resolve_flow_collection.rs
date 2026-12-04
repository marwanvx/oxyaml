//! Port of `compose/resolve-flow-collection.js`.

use super::compose_node::{compose_empty_node, compose_node};
use super::resolve_end::resolve_end;
use super::resolve_props::{Next, Props, PropsOpts, resolve_props};
use super::util_contains_newline::contains_newline;
use super::util_map_includes::MapKeySet;
use super::{Ctx, Pos, Res, Sink, Thrown, key_node};
use crate::cst::{self, Ty};
use crate::errors::{self, ErrorCode};
use crate::nodes::{FlowTokenState, Map, Node, NodeKind, NodeRange, Pair, Seq};
use crate::schema::Tag;
use text_size::TextSize;

fn is_block(token: Option<&cst::Node<'_>>) -> bool {
    matches!(token, Some(cst::Node::BlockMap(_) | cst::Node::BlockSeq(_)))
}

/// What the collection accumulates: `YAMLMap` pairs or `YAMLSeq` items.
enum Items {
    Map(Vec<Pair>),
    Seq(Vec<Node>),
}

pub(crate) fn resolve_flow_collection(
    ctx: &mut Ctx,
    fc: &cst::FlowCollection<'_>,
    sink: &mut Sink<'_>,
    _tag: Option<&Tag>,
) -> Res<Node> {
    let is_map = fc.start.source == "{";
    let fc_name = if is_map { "flow map" } else { "flow sequence" };
    let mut items = if is_map {
        Items::Map(Vec::with_capacity(fc.items.len()))
    } else {
        Items::Seq(Vec::with_capacity(fc.items.len()))
    };
    let mut coll_comment: Option<String> = None;
    fn append(c: &mut Option<String>, text: &str) {
        match c {
            Some(c) => {
                c.push('\n');
                c.push_str(text);
            }
            None => *c = Some(text.to_owned()),
        }
    }
    let at_root = ctx.at_root;
    if at_root {
        ctx.at_root = false;
    }
    if ctx.at_key {
        ctx.at_key = false;
    }
    let mut offset = fc.offset + fc.start.source.len();
    let mut key_set = MapKeySet::default();
    let n_items = fc.items.len();
    for (i, coll_item) in fc.items.iter().enumerate() {
        let start = coll_item.start.as_slice();
        let key = key_node(coll_item);
        let sep = coll_item.sep.as_deref();
        let value = coll_item.value.as_deref();
        let mut props = resolve_props(
            start,
            &PropsOpts {
                flow: Some(fc_name),
                indicator: Ty::ExplicitKeyInd,
                next: key
                    .map(Next::of_node)
                    .or_else(|| sep.and_then(<[_]>::first).map(Next::of_tok)),
                offset,
                parent_indent: fc.indent,
                start_on_newline: false,
            },
            sink,
        );
        if props.found.is_none() {
            if props.anchor.is_none() && props.tag.is_none() && sep.is_none() && value.is_none() {
                if i == 0 && props.comma.is_some() {
                    if let Some(c) = props.comma {
                        sink.error(
                            Pos::tok(c),
                            ErrorCode::UnexpectedToken,
                            errors::unexpected_comma_in(fc_name),
                        );
                    }
                } else if i + 1 < n_items {
                    sink.error(
                        Pos::At(props.start),
                        ErrorCode::UnexpectedToken,
                        errors::unexpected_empty_item(fc_name),
                    );
                }
                if !props.comment.is_empty() {
                    append(&mut coll_comment, &props.comment);
                }
                offset = props.end;
                continue;
            }
            if !is_map && ctx.options.strict && contains_newline(key) {
                if let Some(k) = key {
                    sink.error(
                        Pos::node(k),
                        ErrorCode::MultilineImplicitKey,
                        errors::FLOW_SEQ_KEY_ONE_LINE,
                    );
                }
            }
        }
        if i == 0 {
            if let Some(c) = props.comma {
                sink.error(
                    Pos::tok(c),
                    ErrorCode::UnexpectedToken,
                    errors::unexpected_comma_in(fc_name),
                );
            }
        } else {
            if props.comma.is_none() {
                sink.error(
                    Pos::At(props.start),
                    ErrorCode::MissingChar,
                    errors::missing_comma_between(fc_name),
                );
            }
            if !props.comment.is_empty() {
                let mut prev_item_comment = "";
                for st in start {
                    match st.ty {
                        Ty::Comma | Ty::Space => {}
                        Ty::Comment => {
                            prev_item_comment = st.source.get(1..).unwrap_or("");
                            break;
                        }
                        _ => break,
                    }
                }
                if !prev_item_comment.is_empty() {
                    // coll.items[coll.items.length - 1]; for a pair: prev.value ?? prev.key
                    let prev: Option<&mut Node> = match &mut items {
                        Items::Map(p) => p.last_mut().map(|p| match &mut p.value {
                            Some(v) => v,
                            None => &mut p.key,
                        }),
                        Items::Seq(s) => s.last_mut(),
                    };
                    let Some(prev) = prev else {
                        return Err(Thrown(errors::undefined_property("comment")));
                    };
                    prev.append_comment(prev_item_comment);
                    props.comment = props
                        .comment
                        .get(prev_item_comment.len() + 1..)
                        .unwrap_or("")
                        .to_owned();
                }
            }
        }
        if !is_map && sep.is_none() && props.found.is_none() {
            // item is a value in a seq
            // → key & sep are empty, start does not include ? or :
            let value_node = match value {
                Some(v) => compose_node(ctx, v, &props, sink)?,
                None => compose_empty_node(ctx, props.end, sep, None, &props, sink),
            };
            offset = value_node.range.end_usize();
            let range = value_node.range;
            if let Items::Seq(s) = &mut items {
                s.push(value_node);
            }
            if is_block(value) {
                sink.error(
                    Pos::Span(usize::from(range.start), usize::from(range.value_end)),
                    ErrorCode::BlockInFlow,
                    errors::BLOCK_IN_FLOW,
                );
            }
        } else {
            // item is a key+value pair
            // key value
            ctx.at_key = true;
            let key_start = props.end;
            let mut key_node_c = match key {
                Some(k) => compose_node(ctx, k, &props, sink)?,
                None => compose_empty_node(ctx, key_start, Some(start), None, &props, sink),
            };
            if is_block(key) {
                sink.error(
                    Pos::Span(
                        key_node_c.range.start_usize(),
                        key_node_c.range.value_end_usize(),
                    ),
                    ErrorCode::BlockInFlow,
                    errors::BLOCK_IN_FLOW,
                );
            }
            ctx.at_key = false;
            // value properties
            let value_props: Props<'_> = resolve_props(
                sep.unwrap_or(&[]),
                &PropsOpts {
                    flow: Some(fc_name),
                    indicator: Ty::MapValueInd,
                    next: value.map(Next::of_node),
                    offset: key_node_c.range.end_usize(),
                    parent_indent: fc.indent,
                    start_on_newline: false,
                },
                sink,
            );
            if let Some(found) = value_props.found {
                if !is_map && props.found.is_none() && ctx.options.strict {
                    if let Some(sep) = sep {
                        for st in sep {
                            if st.offset == found.offset {
                                break;
                            }
                            if st.ty == Ty::Newline {
                                sink.error(
                                    Pos::tok(st),
                                    ErrorCode::MultilineImplicitKey,
                                    errors::FLOW_SEQ_KEY_ONE_LINE,
                                );
                                break;
                            }
                        }
                    }
                    if sink.exceeds_key_length(props.start, found.offset) {
                        sink.error(
                            Pos::tok(found),
                            ErrorCode::Key1024Chars,
                            errors::FLOW_KEY_OVER_1024,
                        );
                    }
                }
            } else if let Some(v) = value {
                let colon = match v {
                    cst::Node::Scalar(s) => s.source.starts_with(':'),
                    cst::Node::Source(t) => t.source.starts_with(':'),
                    cst::Node::DocEnd(d) => d.source.starts_with(':'),
                    cst::Node::Directive { source, .. } | cst::Node::Error { source, .. } => {
                        source.starts_with(':')
                    }
                    cst::Node::BlockScalar(b) => b.source.starts_with(':'),
                    _ => false,
                };
                if colon {
                    sink.error(
                        Pos::node(v),
                        ErrorCode::MissingChar,
                        errors::missing_space_after_colon(fc_name),
                    );
                } else {
                    sink.error(
                        Pos::At(value_props.start),
                        ErrorCode::MissingChar,
                        errors::missing_comma_or_colon(fc_name),
                    );
                }
            }
            // value value
            let value_node = match value {
                Some(v) => Some(compose_node(ctx, v, &value_props, sink)?),
                None if value_props.found.is_some() => Some(compose_empty_node(
                    ctx,
                    value_props.end,
                    sep,
                    None,
                    &value_props,
                    sink,
                )),
                None => None,
            };
            if let Some(vn) = &value_node {
                if is_block(value) {
                    sink.error(
                        Pos::Span(vn.range.start_usize(), vn.range.value_end_usize()),
                        ErrorCode::BlockInFlow,
                        errors::BLOCK_IN_FLOW,
                    );
                }
            } else if !value_props.comment.is_empty() {
                key_node_c.append_comment(&value_props.comment);
            }
            if is_map
                && let Items::Map(pairs) = &items
                && key_set.check_and_insert(ctx, pairs, &key_node_c)
            {
                sink.error(
                    Pos::At(key_start),
                    ErrorCode::DuplicateKey,
                    errors::DUPLICATE_KEY,
                );
            }
            let next_offset = value_node
                .as_ref()
                .map_or(value_props.end, |v| v.range.end_usize());
            match &mut items {
                Items::Map(pairs) => pairs.push(Pair {
                    key: key_node_c,
                    value: value_node,
                }),
                Items::Seq(seq_items) => {
                    let end_range = value_node.as_ref().map_or(key_node_c.range, |v| v.range);
                    let range = NodeRange {
                        start: key_node_c.range.start,
                        value_end: end_range.value_end,
                        end: end_range.end,
                    };
                    seq_items.push(Node::new(
                        range,
                        NodeKind::Map(Map {
                            items: vec![Pair {
                                key: key_node_c,
                                value: value_node,
                            }],
                            flow: true,
                            // Implicit single-pair map in a flow sequence has no `srcToken` upstream.
                            flow_token_state: FlowTokenState::None,
                            flow_end: TextSize::new(0),
                        }),
                    ));
                }
            }
            offset = next_offset;
        }
    }
    let expected_end = if is_map { '}' } else { ']' };
    let mut ee = fc.end.get(1..).unwrap_or_default();
    let ce = fc.end.first();
    let mut ce_pos = offset;
    if let Some(ce) = ce.filter(|c| c.source.len() == 1 && c.source.starts_with(expected_end)) {
        ce_pos = ce.offset + ce.source.len();
    } else {
        let name = if is_map { "Flow map" } else { "Flow sequence" };
        sink.error(
            Pos::At(offset),
            if at_root {
                ErrorCode::MissingChar
            } else {
                ErrorCode::BadIndent
            },
            errors::flow_must_end(name, expected_end, at_root),
        );
        if ce.is_some_and(|c| c.source.len() != 1) {
            ee = &fc.end;
        }
    }
    let range = if ee.is_empty() {
        NodeRange::new(fc.offset, ce_pos, ce_pos)
    } else {
        let (comment, end) = resolve_end(Some(ee), ce_pos, ctx.options.strict, sink);
        if !comment.is_empty() {
            append(&mut coll_comment, &comment);
        }
        NodeRange::new(fc.offset, ce_pos, end)
    };
    let (flow_token_state, flow_end) = FlowTokenState::from_end(fc.end.first().map(|t| t.offset));
    let kind = match items {
        Items::Map(items) => NodeKind::Map(Map {
            items,
            flow: true,
            flow_token_state,
            flow_end,
        }),
        Items::Seq(items) => NodeKind::Seq(Seq {
            items,
            flow: true,
            flow_token_state,
            flow_end,
        }),
    };
    let mut node = Node::new(range, kind);
    if let Some(comment) = coll_comment {
        node.comment = Some(comment);
    }
    Ok(node)
}
