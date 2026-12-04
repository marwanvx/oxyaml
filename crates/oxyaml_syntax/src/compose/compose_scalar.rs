//! Port of `compose/compose-scalar.js`.

use super::resolve_block_scalar::resolve_block_scalar;
use super::resolve_flow_scalar::{ScalarText, resolve_flow_scalar};
use super::{Ctx, Pos, Res, Sink};
use crate::cst::{self, Tok, Ty};
use crate::errors::{self, ErrorCode};
use crate::nodes::{Node, NodeKind, NodeRange, Scalar, ScalarSrcKind, ScalarValue, text_size};
use crate::schema::{Resolver, Schema, Tag, TagDefault, yaml11};

/// The scalar CST tokens `composeScalar` accepts.
pub(crate) enum ScalarTok<'a, 'b> {
    Flow(&'b cst::Scalar<'a>),
    Block(&'b cst::BlockScalar<'a>),
}

pub(crate) fn compose_scalar(
    ctx: &mut Ctx,
    token: ScalarTok<'_, '_>,
    tag_token: Option<&Tok<'_>>,
    sink: &mut Sink<'_>,
) -> Res<Node> {
    let (resolved, token_pos, is_plain, src_token_kind, src_token_len) = match token {
        ScalarTok::Block(b) => {
            let units = b.source.encode_utf16().count();
            (
                resolve_block_scalar(ctx, b, sink)?,
                Pos::Units(b.offset, units),
                false,
                ScalarSrcKind::Block,
                text_size(units),
            )
        }
        ScalarTok::Flow(s) => (
            resolve_flow_scalar(s, ctx.options.strict, sink)?,
            Pos::Span(s.offset, s.offset + s.source.len()),
            s.ty == Ty::Scalar,
            ScalarSrcKind::Flow,
            text_size(s.source.len()),
        ),
    };
    let tag_name = tag_token
        .and_then(|t| {
            ctx.directives.tag_name(t.source, &mut |msg| {
                sink.error(Pos::tok(t), ErrorCode::TagResolveFailed, msg);
            })
        })
        .filter(|n| !n.is_empty());
    let tag = if let (Some(name), Some(tok)) = (&tag_name, tag_token) {
        find_scalar_tag_by_name(ctx, &resolved.value, name, tok, sink)
    } else if is_plain {
        find_scalar_tag_by_test(ctx, &resolved.value, token_pos, sink)
    } else {
        Schema::scalar_tag()
    };
    let err_pos = tag_token.map_or(token_pos, Pos::tok);
    // try { tag.resolve(...) } catch (error) { onError(...); scalar = new Scalar(value) }
    let mut decoded = resolved.value;
    let resolved_tag = if tag.resolver == Resolver::Binary {
        let text = decoded.into_owned();
        let result = if ctx.keep_scalar_source {
            yaml11::browser_binary(&text).map_err(str::to_owned)
        } else {
            Ok(yaml11::binary(&text))
        };
        decoded = ScalarText::Decoded(text);
        result.map(|bytes| Some(ScalarValue::Binary(bytes)))
    } else {
        tag.resolve_scalar(&decoded.to_lossy(), &mut |msg| {
            sink.error(err_pos, ErrorCode::TagResolveFailed, msg);
        })
    };
    let (value, source) = match resolved_tag.unwrap_or_else(|msg| {
        sink.error(err_pos, ErrorCode::TagResolveFailed, msg);
        None
    }) {
        Some(value) => {
            let source = (ctx.keep_scalar_source
                || matches!(
                    value,
                    ScalarValue::Bool(_)
                        | ScalarValue::Undefined
                        | ScalarValue::Binary(_)
                        | ScalarValue::Timestamp(_)
                        | ScalarValue::MergeKey
                ))
            .then(|| decoded.into_owned());
            (value, source)
        }
        None => {
            let text = decoded.into_owned();
            let source = ctx.keep_scalar_source.then(|| text.clone());
            (text.into(), source)
        }
    };
    let [start, value_end, end] = resolved.range;
    let mut node = Node::new(
        NodeRange::new(start, value_end, end),
        NodeKind::Scalar(Scalar {
            value,
            style: resolved.style,
            source: source.map(Box::new),
            src_token_kind,
            src_token_len,
        }),
    );
    if let Some(name) = tag_name {
        node.tag = Some(name);
    }
    node.custom_tag_return_type = tag.return_type;
    if !resolved.comment.is_empty() {
        node.comment = Some(resolved.comment);
    }
    Ok(node)
}

/// `findScalarTagByName(schema, value, tagName, tagToken, onError)`
fn find_scalar_tag_by_name(
    ctx: &mut Ctx,
    value: &ScalarText<'_>,
    tag_name: &str,
    tag_token: &Tok<'_>,
    sink: &mut Sink<'_>,
) -> Tag {
    if tag_name == "!" {
        return Schema::scalar_tag(); // non-specific tag
    }
    let lossy = value.to_lossy();
    let mut match_with_test: Vec<&Tag> = Vec::new();
    for tag in &ctx.schema.tags {
        if tag.collection.is_none() && tag.tag == tag_name {
            if tag.default != TagDefault::No && tag.has_test() {
                match_with_test.push(tag);
            } else {
                return tag.clone();
            }
        }
    }
    for tag in match_with_test {
        if tag.test(&lossy) == Some(true) {
            return tag.clone();
        }
    }
    let kt = ctx
        .schema
        .known_tags
        .iter()
        .find(|t| t.tag == tag_name)
        .cloned();
    if let Some(kt) = kt.filter(|t| t.collection.is_none()) {
        // Ensure that the known tag is available for stringifying, but does not get used by default.
        ctx.schema.tags.push(Tag {
            default: TagDefault::No,
            ..kt.clone()
        });
        return kt;
    }
    sink.report(
        Pos::tok(tag_token),
        ErrorCode::TagResolveFailed,
        errors::unresolved_tag(tag_name),
        tag_name != "tag:yaml.org,2002:str",
    );
    Schema::scalar_tag()
}

/// `findScalarTagByTest(ctx, value, token, onError)`
fn find_scalar_tag_by_test(
    ctx: &Ctx,
    value: &ScalarText<'_>,
    token_pos: Pos,
    sink: &mut Sink<'_>,
) -> Tag {
    let lossy = value.to_lossy();
    if ctx.schema.compat.is_none()
        && !Schema::may_resolve_plain(ctx.directives.yaml.version, &lossy)
    {
        return Schema::scalar_tag();
    }
    let tag = ctx
        .schema
        .tags
        .iter()
        .find(|t| {
            (t.default == TagDefault::Yes || (ctx.at_key && t.default == TagDefault::Key))
                && t.test(&lossy) == Some(true)
        })
        .cloned()
        .unwrap_or_else(Schema::scalar_tag);
    if let Some(compat) = &ctx.schema.compat {
        let c = compat
            .iter()
            .find(|t| t.default != TagDefault::No && t.test(&lossy) == Some(true))
            .cloned()
            .unwrap_or_else(Schema::scalar_tag);
        if tag.tag != c.tag {
            let ts = ctx.directives.tag_string(&tag.tag);
            let cs = ctx.directives.tag_string(&c.tag);
            sink.report(
                token_pos,
                ErrorCode::TagResolveFailed,
                errors::value_parsed_as_either(&ts, &cs),
                true,
            );
        }
    }
    tag
}
