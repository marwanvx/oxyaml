//! Port of `compose/resolve-block-map.js`.

use super::compose_node::{compose_empty_node, compose_node};
use super::resolve_props::{Next, PropsOpts, resolve_props};
use super::util_contains_newline::contains_newline;
use super::util_flow_indent_check::flow_indent_check;
use super::util_map_includes::MapKeySet;
use super::{Ctx, Pos, Res, Sink, key_node};
use crate::cst::{self, Ty};
use crate::errors::{self, ErrorCode};
use crate::nodes::{FlowTokenState, Map, Node, NodeKind, NodeRange, Pair};
use crate::schema::Tag;
use text_size::TextSize;

pub(crate) fn resolve_block_map(
    ctx: &mut Ctx,
    bm: &cst::Collection<'_>,
    sink: &mut Sink<'_>,
    _tag: Option<&Tag>,
) -> Res<Node> {
    let mut map = Node::new(
        NodeRange::new(0, 0, 0),
        NodeKind::Map(Map {
            items: Vec::new(),
            flow: false,
            flow_token_state: FlowTokenState::None,
            flow_end: TextSize::new(0),
        }),
    );
    let mut items = Vec::with_capacity(bm.items.len());
    let mut key_set = MapKeySet::default();
    if ctx.at_root {
        ctx.at_root = false;
    }
    let mut offset = bm.offset;
    let mut comment_end: Option<usize> = None;
    for item in &bm.items {
        let start = item.start.as_slice();
        let key = key_node(item);
        let sep = item.sep.as_deref();
        let value = item.value.as_deref();
        // key properties
        let key_props = resolve_props(
            start,
            &PropsOpts {
                flow: None,
                indicator: Ty::ExplicitKeyInd,
                next: key
                    .map(Next::of_node)
                    .or_else(|| sep.and_then(<[_]>::first).map(Next::of_tok)),
                offset,
                parent_indent: bm.indent,
                start_on_newline: true,
            },
            sink,
        );
        let implicit_key = key_props.found.is_none();
        if implicit_key {
            if let Some(key) = key {
                if matches!(key, cst::Node::BlockSeq(_)) {
                    sink.error(
                        Pos::At(offset),
                        ErrorCode::BlockAsImplicitKey,
                        errors::SEQ_AS_IMPLICIT_KEY,
                    );
                } else if key.indent().is_some_and(|i| i != bm.indent) {
                    sink.error(Pos::At(offset), ErrorCode::BadIndent, errors::START_COL);
                }
            }
            if key_props.anchor.is_none() && key_props.tag.is_none() && sep.is_none() {
                comment_end = Some(key_props.end);
                if !key_props.comment.is_empty() {
                    map.append_comment(&key_props.comment);
                }
                continue;
            }
            if key_props.newline_after_prop.is_some() || contains_newline(key) {
                let pos = key
                    .map(Pos::node)
                    .or_else(|| start.last().map(Pos::tok))
                    .unwrap_or(Pos::At(offset));
                sink.error(
                    pos,
                    ErrorCode::MultilineImplicitKey,
                    errors::IMPLICIT_KEY_ONE_LINE,
                );
            }
        } else if key_props.found.map(|f| f.indent) != Some(bm.indent) {
            sink.error(Pos::At(offset), ErrorCode::BadIndent, errors::START_COL);
        }
        // key value
        ctx.at_key = true;
        let key_start = key_props.end;
        let mut key_node_c = match key {
            Some(k) => compose_node(ctx, k, &key_props, sink)?,
            None => compose_empty_node(ctx, key_start, Some(start), None, &key_props, sink),
        };
        if ctx.schema.compat.is_some() {
            flow_indent_check(bm.indent, key, sink)?;
        }
        ctx.at_key = false;
        if key_set.check_and_insert(ctx, &items, &key_node_c) {
            sink.error(
                Pos::At(key_start),
                ErrorCode::DuplicateKey,
                errors::DUPLICATE_KEY,
            );
        }
        // value properties
        let value_props = resolve_props(
            sep.unwrap_or(&[]),
            &PropsOpts {
                flow: None,
                indicator: Ty::MapValueInd,
                next: value.map(Next::of_node),
                offset: key_node_c.range.end_usize(),
                parent_indent: bm.indent,
                start_on_newline: key.is_none_or(|k| matches!(k, cst::Node::BlockScalar(_))),
            },
            sink,
        );
        offset = value_props.end;
        if let Some(found) = value_props.found {
            if implicit_key {
                if matches!(value, Some(cst::Node::BlockMap(_))) && !value_props.has_newline {
                    sink.error(
                        Pos::At(offset),
                        ErrorCode::BlockAsImplicitKey,
                        errors::NESTED_COMPACT_MAP,
                    );
                }
                if ctx.options.strict && sink.exceeds_key_length(key_props.start, found.offset) {
                    sink.error(
                        Pos::Span(
                            key_node_c.range.start_usize(),
                            key_node_c.range.value_end_usize(),
                        ),
                        ErrorCode::Key1024Chars,
                        errors::BLOCK_KEY_OVER_1024,
                    );
                }
            }
            // value value
            let value_node = match value {
                Some(v) => compose_node(ctx, v, &value_props, sink)?,
                None => compose_empty_node(ctx, offset, sep, None, &value_props, sink),
            };
            if ctx.schema.compat.is_some() {
                flow_indent_check(bm.indent, value, sink)?;
            }
            offset = value_node.range.end_usize();
            items.push(Pair {
                key: key_node_c,
                value: Some(value_node),
            });
        } else {
            // key with no value
            if implicit_key {
                sink.error(
                    Pos::Span(
                        key_node_c.range.start_usize(),
                        key_node_c.range.value_end_usize(),
                    ),
                    ErrorCode::MissingChar,
                    errors::KEY_WITHOUT_VALUE,
                );
            }
            if !value_props.comment.is_empty() {
                key_node_c.append_comment(&value_props.comment);
            }
            items.push(Pair {
                key: key_node_c,
                value: None,
            });
        }
    }
    if let Some(ce) = comment_end.filter(|c| *c != 0 && *c < offset) {
        sink.error(
            Pos::At(ce),
            ErrorCode::Impossible,
            errors::MAP_COMMENT_TRAILING,
        );
    }
    map.range = NodeRange::new(bm.offset, offset, comment_end.unwrap_or(offset));
    if let NodeKind::Map(m) = &mut map.kind {
        m.items = items;
    }
    Ok(map)
}
