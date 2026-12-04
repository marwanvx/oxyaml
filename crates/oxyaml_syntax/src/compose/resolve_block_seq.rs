//! Port of `compose/resolve-block-seq.js`.

use super::compose_node::{compose_empty_node, compose_node};
use super::resolve_props::{Next, PropsOpts, resolve_props};
use super::util_flow_indent_check::flow_indent_check;
use super::{Ctx, Pos, Res, Sink};
use crate::cst::{self, Ty};
use crate::errors::{self, ErrorCode};
use crate::nodes::{FlowTokenState, Node, NodeKind, NodeRange, Seq};
use crate::schema::Tag;
use text_size::TextSize;

pub(crate) fn resolve_block_seq(
    ctx: &mut Ctx,
    bs: &cst::Collection<'_>,
    sink: &mut Sink<'_>,
    _tag: Option<&Tag>,
) -> Res<Node> {
    let mut comment: Option<String> = None;
    let mut items = Vec::with_capacity(bs.items.len());
    if ctx.at_root {
        ctx.at_root = false;
    }
    if ctx.at_key {
        ctx.at_key = false;
    }
    let mut offset = bs.offset;
    let mut comment_end: Option<usize> = None;
    for item in &bs.items {
        let start = item.start.as_slice();
        let value = item.value.as_deref();
        let props = resolve_props(
            start,
            &PropsOpts {
                flow: None,
                indicator: Ty::SeqItemInd,
                next: value.map(Next::of_node),
                offset,
                parent_indent: bs.indent,
                start_on_newline: true,
            },
            sink,
        );
        if props.found.is_none() {
            if props.anchor.is_some() || props.tag.is_some() || value.is_some() {
                if matches!(value, Some(cst::Node::BlockSeq(_))) {
                    sink.error(
                        Pos::At(props.end),
                        ErrorCode::BadIndent,
                        errors::SEQ_START_COL,
                    );
                } else {
                    sink.error(
                        Pos::At(offset),
                        ErrorCode::MissingChar,
                        errors::SEQ_ITEM_WITHOUT_INDICATOR,
                    );
                }
            } else {
                comment_end = Some(props.end);
                if !props.comment.is_empty() {
                    comment = Some(props.comment.clone());
                }
                continue;
            }
        }
        let node = match value {
            Some(v) => compose_node(ctx, v, &props, sink)?,
            None => compose_empty_node(ctx, props.end, Some(start), None, &props, sink),
        };
        if ctx.schema.compat.is_some() {
            flow_indent_check(bs.indent, value, sink)?;
        }
        offset = node.range.end_usize();
        items.push(node);
    }
    let mut seq = Node::new(
        NodeRange::new(bs.offset, offset, comment_end.unwrap_or(offset)),
        NodeKind::Seq(Seq {
            items,
            flow: false,
            flow_token_state: FlowTokenState::None,
            flow_end: TextSize::new(0),
        }),
    );
    if let Some(comment) = comment {
        seq.comment = Some(comment);
    }
    Ok(seq)
}
