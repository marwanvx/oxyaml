mod collections;
mod documents;
mod scalars;

use oxyaml_syntax::{MAX_DEPTH, Node as YamlNode, NodeKind as YamlKind, ScalarStyle, cst};

use super::context::Context;
use super::factories::{create_anchor, create_content, create_tag};
use super::utils::{extract_comments, tokens};
use super::{Content, Node, NodeId, NodeKind, YamlSyntaxError};

use collections::{transform_flow_map, transform_flow_seq, transform_map, transform_seq};
pub(super) use documents::transform_documents;
use scalars::{
    transform_alias, transform_block_folded, transform_block_literal, transform_plain,
    transform_quote_double, transform_quote_single,
};

type Res<T> = Result<T, YamlSyntaxError>;

/// yaml-unist-parser's `TransformNodeProperties` from `transforms/transform.ts`.
#[derive(Clone, Copy)]
struct TransformNodeProperties<'a, 't> {
    tokens: &'a [cst::Tok<'t>],
    depth: usize,
}

/// yaml-unist-parser's `transforms/transform.ts`.
fn transform_node(
    node: &YamlNode,
    source: Option<&cst::Node<'_>>,
    context: &mut Context<'_>,
    props: TransformNodeProperties<'_, '_>,
) -> Res<NodeId> {
    if props.depth > MAX_DEPTH {
        return Err(YamlSyntaxError::transform(
            context,
            node.range.start.into(),
            "YAML nesting limit exceeded",
        ));
    }
    match &node.kind {
        YamlKind::Alias(alias) => transform_alias(node, alias, source, context, props),
        YamlKind::Map(map) if map.flow => transform_flow_map(node, map, source, context, props),
        YamlKind::Map(map) => transform_map(node, map, source, context, props),
        YamlKind::Seq(seq) if seq.flow => transform_flow_seq(
            node,
            collections::SeqItems::Nodes(&seq.items),
            source,
            context,
            props,
        ),
        YamlKind::Seq(seq) => transform_seq(
            node,
            collections::SeqItems::Nodes(&seq.items),
            source,
            context,
            props,
        ),
        YamlKind::PairSeq(seq) if seq.flow => transform_flow_seq(
            node,
            collections::SeqItems::Pairs(&seq.items),
            source,
            context,
            props,
        ),
        YamlKind::PairSeq(seq) => transform_seq(
            node,
            collections::SeqItems::Pairs(&seq.items),
            source,
            context,
            props,
        ),
        YamlKind::Scalar(scalar) => match scalar.style {
            Some(ScalarStyle::BlockFolded) => {
                transform_block_folded(node, scalar, source, context, props)
            }
            Some(ScalarStyle::BlockLiteral) => {
                transform_block_literal(node, scalar, source, context, props)
            }
            Some(ScalarStyle::Plain) => transform_plain(node, scalar, source, context, props),
            Some(ScalarStyle::QuoteDouble) => {
                transform_quote_double(node, scalar, source, context, props)
            }
            Some(ScalarStyle::QuoteSingle) => {
                transform_quote_single(node, scalar, source, context, props)
            }
            None => Err(YamlSyntaxError::transform(
                context,
                node.range.start.into(),
                "Unexpected scalar type: undefined",
            )),
        },
    }
}

/// yaml-unist-parser's `transforms/transform.ts`.
fn is_empty_node(node: Option<&YamlNode>, props: TransformNodeProperties<'_, '_>) -> bool {
    node.is_none_or(|node| {
        node.range.start == node.range.value_end
            && props.tokens.iter().all(|t| t.ty == cst::Ty::Comment)
    })
}

/// yaml-unist-parser's `transforms/content.ts`.
fn transform_content_properties(
    node: &YamlNode,
    props: TransformNodeProperties<'_, '_>,
    context: &mut Context<'_>,
) -> Res<Content> {
    let mut middle_comments = Vec::new();
    let mut first_tag_or_anchor = None;
    let mut tag = None;
    let mut anchor = None;
    for token in props.tokens {
        let start = token.offset;
        let end = start + token.source.len();
        match token.ty {
            cst::Ty::Tag => {
                first_tag_or_anchor.get_or_insert(start);
                let mut resolved_tag = node.tag.as_deref().unwrap_or_else(|| {
                    token
                        .source
                        .strip_prefix("!!")
                        .or_else(|| token.source.strip_prefix('!'))
                        .unwrap_or("")
                });
                if resolved_tag == "!" {
                    resolved_tag = "tag:yaml.org,2002:str";
                }
                tag = Some(create_tag(
                    context,
                    context.transform_range(start, end),
                    resolved_tag.to_owned(),
                ));
            }
            cst::Ty::Anchor => {
                first_tag_or_anchor.get_or_insert(start);
                // A !!pairs resolver can move a mapping's anchor token onto its unanchored key.
                let value = node.anchor.as_ref().map(|anchor| anchor.name.clone());
                anchor = Some(create_anchor(
                    context,
                    context.transform_range(start, end),
                    value,
                ));
            }
            cst::Ty::Comment => {
                let comment = context.transform_comment(token);
                if first_tag_or_anchor
                    .is_some_and(|first| first <= start && end <= usize::from(node.range.start))
                {
                    middle_comments.push(comment);
                }
            }
            _ => {
                return Err(unexpected_token(
                    context,
                    token,
                    "Unexpected content property token type",
                ));
            }
        }
    }
    Ok(create_content(tag, anchor, middle_comments))
}

/// yaml-unist-parser's `transforms/comment.ts`.
pub(super) fn transform_comment(comment: &cst::Tok<'_>, context: &mut Context<'_>) -> NodeId {
    let position = context.transform_range(comment.offset, comment.offset + comment.source.len());
    context.add(Node {
        kind: NodeKind::Comment(comment.source.strip_prefix('#').unwrap_or("").to_owned()),
        position,
        children: Vec::new(),
        content: None,
        leading_comments: Vec::new(),
        trailing_comment: None,
        indicator_comment: None,
        end_comments: Vec::new(),
        parent: None,
    })
}

fn unexpected_token(context: &Context<'_>, token: &cst::Tok<'_>, message: &str) -> YamlSyntaxError {
    YamlSyntaxError::transform(
        context,
        token.offset,
        format!("{message}: {}", token.ty.as_str()),
    )
}

fn check_end(tail: &[cst::Tok<'_>], context: &mut Context<'_>, message: &str) -> Res<()> {
    if let Some(token) = extract_comments(tail, context).first() {
        return Err(unexpected_token(context, token, message));
    }
    Ok(())
}

fn source_offset(node: &cst::Node<'_>) -> usize {
    match node {
        cst::Node::Source(t) => t.offset,
        cst::Node::Document(t) => t.offset,
        cst::Node::DocEnd(t) => t.offset,
        cst::Node::Scalar(t) => t.offset,
        cst::Node::BlockScalar(t) => t.offset,
        cst::Node::BlockMap(t) | cst::Node::BlockSeq(t) => t.offset,
        cst::Node::Flow(t) => t.offset,
        cst::Node::Directive { offset, .. } | cst::Node::Error { offset, .. } => *offset,
    }
}
