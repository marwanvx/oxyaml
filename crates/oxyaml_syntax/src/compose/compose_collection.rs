//! Port of `compose/compose-collection.js`.

use super::resolve_block_map::resolve_block_map;
use super::resolve_block_seq::resolve_block_seq;
use super::resolve_flow_collection::resolve_flow_collection;
use super::resolve_props::Props;
use super::{Ctx, Pos, Res, Sink};
use crate::cst;
use crate::errors::{self, ErrorCode};
use crate::nodes::{Node, NodeKind};
use crate::schema::{CollectionKind, Resolver, Tag, TagDefault, yaml11};

const MAP_TAG: &str = "tag:yaml.org,2002:map";
const SEQ_TAG: &str = "tag:yaml.org,2002:seq";

/// `resolveCollection(CN, ctx, token, onError, tagName, tag)`
fn resolve_collection(
    ctx: &mut Ctx,
    token: &cst::Node<'_>,
    sink: &mut Sink<'_>,
    tag_name: Option<&str>,
    tag: Option<&Tag>,
) -> Res<Node> {
    let mut coll = match token {
        cst::Node::BlockMap(bm) => resolve_block_map(ctx, bm, sink, tag)?,
        cst::Node::BlockSeq(bs) => resolve_block_seq(ctx, bs, sink, tag)?,
        cst::Node::Flow(fc) => resolve_flow_collection(ctx, fc, sink, tag)?,
        // composeCollection is only called with collection tokens
        _ => {
            let o = super::node_offset(token);
            return Ok(Node::new(
                crate::nodes::NodeRange::new(o, o, o),
                NodeKind::Seq(crate::nodes::Seq {
                    items: Vec::new(),
                    flow: false,
                    flow_token_state: crate::nodes::FlowTokenState::None,
                    flow_end: text_size::TextSize::new(0),
                }),
            ));
        }
    };
    let coll_tag_name = match coll.kind {
        NodeKind::Map(_) => MAP_TAG,
        _ => SEQ_TAG,
    };
    // If we got a tagName matching the class, or the tag name is '!',
    // then use the tagName from the node class used to create it.
    if tag_name == Some("!") || tag_name == Some(coll_tag_name) {
        coll.tag = Some(coll_tag_name.to_owned());
        return Ok(coll);
    }
    if let Some(n) = tag_name {
        coll.tag = Some(n.to_owned());
    }
    Ok(coll)
}

pub(crate) fn compose_collection(
    ctx: &mut Ctx,
    token: &cst::Node<'_>,
    props: &Props<'_>,
    sink: &mut Sink<'_>,
) -> Res<Node> {
    let tag_token = props.tag.as_ref();
    let tag_name: Option<String> = tag_token
        .and_then(|t| {
            ctx.directives.tag_name(t.source, &mut |msg| {
                sink.error(Pos::tok(t), ErrorCode::TagResolveFailed, msg);
            })
        })
        .filter(|n| !n.is_empty());
    if matches!(token, cst::Node::BlockSeq(_)) {
        let nl = props.newline_after_prop.as_ref();
        let last_prop = match (&props.anchor, tag_token) {
            (Some(a), Some(t)) => Some(if a.offset > t.offset { a } else { t }),
            (a, t) => a.as_ref().or(t),
        };
        if let Some(lp) = last_prop {
            if nl.is_none_or(|nl| nl.offset < lp.offset) {
                sink.error(
                    Pos::tok(lp),
                    ErrorCode::MissingChar,
                    errors::MISSING_NEWLINE_AFTER_SEQ_PROPS,
                );
            }
        }
    }
    let exp_type = match token {
        cst::Node::BlockMap(_) => CollectionKind::Map,
        cst::Node::BlockSeq(_) => CollectionKind::Seq,
        cst::Node::Flow(f) if f.start.source == "{" => CollectionKind::Map,
        _ => CollectionKind::Seq,
    };
    // shortcut: check if it's a generic YAMLMap or YAMLSeq before jumping into the custom tag logic.
    let (Some(tag_token), Some(name)) = (tag_token, tag_name.as_deref()) else {
        return resolve_collection(ctx, token, sink, tag_name.as_deref(), None);
    };
    if name == "!"
        || (name == MAP_TAG && exp_type == CollectionKind::Map)
        || (name == SEQ_TAG && exp_type == CollectionKind::Seq)
    {
        return resolve_collection(ctx, token, sink, Some(name), None);
    }
    let mut tag = ctx
        .schema
        .tags
        .iter()
        .find(|t| t.tag == name && t.collection == Some(exp_type))
        .cloned();
    if tag.is_none() {
        let kt = ctx
            .schema
            .known_tags
            .iter()
            .find(|t| t.tag == name)
            .cloned();
        match kt {
            Some(kt) if kt.collection == Some(exp_type) => {
                ctx.schema.tags.push(Tag {
                    default: TagDefault::No,
                    ..kt.clone()
                });
                tag = Some(kt);
            }
            kt => {
                if let Some(kt) = kt {
                    sink.report(
                        Pos::tok(tag_token),
                        ErrorCode::BadCollectionType,
                        errors::bad_collection_type(
                            &kt.tag,
                            exp_type.as_str(),
                            kt.collection.map_or("scalar", CollectionKind::as_str),
                        ),
                        true,
                    );
                } else {
                    sink.report(
                        Pos::tok(tag_token),
                        ErrorCode::TagResolveFailed,
                        errors::unresolved_tag(name),
                        true,
                    );
                }
                return resolve_collection(ctx, token, sink, Some(name), None);
            }
        }
    }
    let mut node = resolve_collection(ctx, token, sink, Some(name), tag.as_ref())?;
    // tag.resolve?.(coll, msg => onError(tagToken, 'TAG_RESOLVE_FAILED', msg), options) ?? coll
    let mut on_err = |msg: &str| sink.error(Pos::tok(tag_token), ErrorCode::TagResolveFailed, msg);
    match tag.as_ref().map(|t| t.resolver) {
        Some(Resolver::Omap) => yaml11::resolve_omap(&mut node, &mut on_err),
        Some(Resolver::Pairs) => yaml11::resolve_pairs(&mut node, &mut on_err),
        Some(Resolver::Set) => yaml11::resolve_set(&node, &mut on_err),
        _ => {}
    }
    node.tag = Some(name.to_owned());
    node.custom_tag_return_type = tag.and_then(|t| t.return_type);
    Ok(node)
}
