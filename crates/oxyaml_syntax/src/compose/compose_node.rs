//! Port of `compose/compose-node.js`.

use super::compose_collection::compose_collection;
use super::compose_scalar::{ScalarTok, compose_scalar};
use super::resolve_end::resolve_end;
use super::resolve_props::Props;
use super::util_empty_scalar_position::empty_scalar_position;
use super::{Ctx, Pos, Res, Sink, Thrown};
use crate::cst::{self, Tok, Ty};
use crate::errors::{self, ErrorCode};
use crate::js::JsString;
use crate::nodes::{
    Alias, Anchor, Node, NodeKind, NodeRange, Scalar, ScalarSrcKind, ScalarValue, text_size,
};
use text_size::{TextRange, TextSize};

/// `node.anchor = anchor.source.substring(1)` with the token's range.
/// `first` is the first anchor token of the props, which differs from `a` (the last) for `&a &b x` (`MULTIPLE_ANCHORS`).
fn anchor_of(a: &Tok<'_>, first: Option<&Tok<'_>>) -> Anchor {
    let range_of =
        |t: &Tok<'_>| TextRange::new(text_size(t.offset), text_size(t.offset + t.source.len()));
    Anchor {
        name: a.source.get(1..).unwrap_or("").to_owned(),
        range: range_of(a),
        first_range: range_of(first.unwrap_or(a)),
    }
}

pub(crate) fn compose_node(
    ctx: &mut Ctx,
    token: &cst::Node<'_>,
    props: &Props<'_>,
    sink: &mut Sink<'_>,
) -> Res<Node> {
    let mut node = match token {
        cst::Node::Scalar(s) if s.ty == Ty::Alias => {
            let alias = compose_alias(ctx, s, sink);
            if props.anchor.is_some() || props.tag.is_some() {
                sink.error(Pos::node(token), ErrorCode::AliasProps, errors::ALIAS_PROPS);
            }
            alias
        }
        cst::Node::Scalar(_) | cst::Node::BlockScalar(_) => {
            let tok = match token {
                cst::Node::Scalar(s) => ScalarTok::Flow(s),
                cst::Node::BlockScalar(b) => ScalarTok::Block(b),
                _ => unreachable!(),
            };
            let mut n = compose_scalar(ctx, tok, props.tag, sink)?;
            if let Some(a) = props.anchor {
                n.anchor = Some(anchor_of(a, props.first_anchor));
            }
            n
        }
        cst::Node::BlockMap(_) | cst::Node::BlockSeq(_) | cst::Node::Flow(_) => {
            if ctx.depth >= ctx.max_depth {
                // Upstream gets here through a JS stack overflow, caught by the same try/catch below.
                sink.error(
                    Pos::node(token),
                    ErrorCode::ResourceExhaustion,
                    errors::STACK_OVERFLOW,
                );
                compose_empty_node(ctx, super::node_offset(token), None, None, props, sink)
            } else {
                ctx.depth += 1;
                let r = compose_collection(ctx, token, props, sink);
                ctx.depth -= 1;
                match r {
                    Ok(mut n) => {
                        if let Some(a) = props.anchor {
                            n.anchor = Some(anchor_of(a, props.first_anchor));
                        }
                        n
                    }
                    // Almost certainly here due to a stack overflow (or a JS exception of the resolvers)
                    Err(Thrown(message)) => {
                        sink.error(Pos::node(token), ErrorCode::ResourceExhaustion, message);
                        compose_empty_node(ctx, super::node_offset(token), None, None, props, sink)
                    }
                }
            }
        }
        _ => {
            let message = if let cst::Node::Error { message, .. } = token {
                message.to_string()
            } else {
                errors::unsupported_token(super::node_type(token))
            };
            sink.error(Pos::node(token), ErrorCode::UnexpectedToken, message);
            compose_empty_node(ctx, super::node_offset(token), None, None, props, sink)
        }
    };
    if let Some(a) = props.anchor {
        if node.anchor.as_ref().is_some_and(|x| x.name.is_empty()) {
            sink.error(Pos::tok(a), ErrorCode::BadAlias, errors::EMPTY_ANCHOR);
        }
    }
    if props.space_before {
        node.space_before = true;
    }
    if !props.comment.is_empty() {
        if matches!(token, cst::Node::Scalar(s) if s.ty == Ty::Scalar && s.source.is_empty()) {
            node.comment = Some(props.comment.clone());
        } else {
            node.comment_before = Some(props.comment.clone());
        }
    }
    Ok(node)
}

/// `composeEmptyNode(ctx, offset, before, pos, props, onError)`
pub(crate) fn compose_empty_node(
    ctx: &mut Ctx,
    offset: usize,
    before: Option<&[Tok<'_>]>,
    pos: Option<usize>,
    props: &Props<'_>,
    sink: &mut Sink<'_>,
) -> Node {
    let token = cst::Scalar {
        ty: Ty::Scalar,
        offset: empty_scalar_position(offset, before, pos),
        indent: 0,
        source: "",
        end: None,
    };
    // an empty plain scalar cannot throw
    let mut node =
        compose_scalar(ctx, ScalarTok::Flow(&token), props.tag, sink).unwrap_or_else(|_| {
            Node::new(
                NodeRange::new(token.offset, token.offset, token.offset),
                NodeKind::Scalar(Scalar {
                    value: ScalarValue::from(JsString::Valid(String::new())),
                    style: None,
                    source: None,
                    src_token_kind: ScalarSrcKind::None,
                    src_token_len: TextSize::new(0),
                }),
            )
        });
    // `composeEmptyNode` never attaches `srcToken` upstream.
    if let NodeKind::Scalar(scalar) = &mut node.kind {
        scalar.src_token_kind = ScalarSrcKind::None;
        scalar.src_token_len = TextSize::new(0);
    }
    if let Some(a) = props.anchor {
        let anchor = anchor_of(a, props.first_anchor);
        let empty = anchor.name.is_empty();
        node.anchor = Some(anchor);
        if empty {
            sink.error(Pos::tok(a), ErrorCode::BadAlias, errors::EMPTY_ANCHOR);
        }
    }
    if props.space_before {
        node.space_before = true;
    }
    if !props.comment.is_empty() {
        node.comment = Some(props.comment.clone());
        node.range.end = text_size(props.end);
    }
    node
}

/// `composeAlias(ctx, token, onError)`
fn compose_alias(ctx: &Ctx, token: &cst::Scalar<'_>, sink: &mut Sink<'_>) -> Node {
    let (offset, source) = (token.offset, token.source);
    let name = source.get(1..).unwrap_or("");
    if name.is_empty() {
        sink.error(Pos::At(offset), ErrorCode::BadAlias, errors::EMPTY_ALIAS);
    }
    if name.ends_with(':') {
        sink.report(
            Pos::At(offset + source.len() - 1),
            ErrorCode::BadAlias,
            errors::ALIAS_ENDING_IN_COLON,
            true,
        );
    }
    let value_end = offset + source.len();
    let (comment, end) = resolve_end(token.end.as_deref(), value_end, ctx.options.strict, sink);
    let mut alias = Node::new(
        NodeRange::new(offset, value_end, end),
        NodeKind::Alias(Alias {
            source: name.to_owned(),
        }),
    );
    if !comment.is_empty() {
        alias.comment = Some(comment);
    }
    alias
}
