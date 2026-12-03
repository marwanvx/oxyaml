use oxyaml_syntax::JsString;

use super::context::Context;
use super::{BlockValue, Content, Node, NodeId, NodeKind, Point, Position};

/// yaml-unist-parser's `factories/position.ts`.
pub(super) fn create_position(start: Point, end: Point) -> Position {
    Position { start, end }
}

/// yaml-unist-parser's `factories/position.ts`.
pub(super) fn create_empty_position(point: Point) -> Position {
    create_position(point, point)
}

/// yaml-unist-parser's `factories/content.ts`.
pub(super) fn create_content(
    tag: Option<NodeId>,
    anchor: Option<NodeId>,
    middle_comments: Vec<NodeId>,
) -> Content {
    Content {
        anchor,
        tag,
        middle_comments,
    }
}

fn create_node(
    ctx: &mut Context<'_>,
    kind: NodeKind,
    position: Position,
    children: Vec<NodeId>,
    content: Option<Content>,
) -> NodeId {
    ctx.add(Node {
        kind,
        position,
        children,
        content,
        leading_comments: Vec::new(),
        indicator_comment: None,
        trailing_comment: None,
        end_comments: Vec::new(),
        parent: None,
    })
}

/// yaml-unist-parser's `factories/root.ts`.
pub(super) fn create_root(
    ctx: &mut Context<'_>,
    position: Position,
    children: Vec<NodeId>,
    comments: Vec<NodeId>,
) -> NodeId {
    create_node(ctx, NodeKind::Root { comments }, position, children, None)
}

/// yaml-unist-parser's `factories/document.ts`.
pub(super) fn create_document(
    ctx: &mut Context<'_>,
    position: Position,
    directives_end_marker: bool,
    document_end_marker: bool,
    head: NodeId,
    body: NodeId,
    trailing_comment: Option<NodeId>,
) -> NodeId {
    let id = create_node(
        ctx,
        NodeKind::Document {
            directives_end_marker,
            document_end_marker,
        },
        position,
        vec![head, body],
        None,
    );
    ctx.nodes[id.0].trailing_comment = trailing_comment;
    id
}

/// yaml-unist-parser's `factories/document-head.ts`.
pub(super) fn create_document_head(
    ctx: &mut Context<'_>,
    position: Position,
    children: Vec<NodeId>,
    end_comments: Vec<NodeId>,
    trailing_comment: Option<NodeId>,
) -> NodeId {
    let id = create_node(ctx, NodeKind::DocumentHead, position, children, None);
    ctx.nodes[id.0].end_comments = end_comments;
    ctx.nodes[id.0].trailing_comment = trailing_comment;
    id
}

/// yaml-unist-parser's `factories/document-body.ts`.
pub(super) fn create_document_body(
    ctx: &mut Context<'_>,
    position: Position,
    content: Option<NodeId>,
    end_comments: Vec<NodeId>,
) -> NodeId {
    let id = create_node(
        ctx,
        NodeKind::DocumentBody,
        position,
        content.into_iter().collect(),
        None,
    );
    ctx.nodes[id.0].end_comments = end_comments;
    id
}

/// yaml-unist-parser's `factories/directive.ts`.
pub(super) fn create_directive(
    ctx: &mut Context<'_>,
    position: Position,
    name: String,
    parameters: Vec<String>,
) -> NodeId {
    create_node(
        ctx,
        NodeKind::Directive { name, parameters },
        position,
        Vec::new(),
        None,
    )
}

/// yaml-unist-parser's `factories/anchor.ts`.
pub(super) fn create_anchor(
    ctx: &mut Context<'_>,
    position: Position,
    value: Option<String>,
) -> NodeId {
    create_node(ctx, NodeKind::Anchor(value), position, Vec::new(), None)
}

/// yaml-unist-parser's `factories/tag.ts`.
pub(super) fn create_tag(ctx: &mut Context<'_>, position: Position, value: String) -> NodeId {
    create_node(ctx, NodeKind::Tag(value), position, Vec::new(), None)
}

/// yaml-unist-parser's `factories/alias.ts`.
pub(super) fn create_alias(
    ctx: &mut Context<'_>,
    position: Position,
    value: String,
    content: Content,
) -> NodeId {
    create_node(
        ctx,
        NodeKind::Alias(value),
        position,
        Vec::new(),
        Some(content),
    )
}

/// yaml-unist-parser's `factories/plain.ts`.
pub(super) fn create_plain(
    ctx: &mut Context<'_>,
    position: Position,
    value: JsString,
    content: Content,
) -> NodeId {
    create_node(
        ctx,
        NodeKind::Plain(value),
        position,
        Vec::new(),
        Some(content),
    )
}

/// yaml-unist-parser's `factories/mapping.ts`.
pub(super) fn create_mapping(
    ctx: &mut Context<'_>,
    position: Position,
    content: Content,
    children: Vec<NodeId>,
) -> NodeId {
    create_node(ctx, NodeKind::Mapping, position, children, Some(content))
}

/// yaml-unist-parser's `factories/sequence.ts`.
pub(super) fn create_sequence(
    ctx: &mut Context<'_>,
    position: Position,
    content: Content,
    children: Vec<NodeId>,
) -> NodeId {
    create_node(ctx, NodeKind::Sequence, position, children, Some(content))
}

/// yaml-unist-parser's `factories/mapping-item.ts`.
pub(super) fn create_mapping_item(
    ctx: &mut Context<'_>,
    position: Position,
    key: NodeId,
    value: NodeId,
) -> NodeId {
    create_node(ctx, NodeKind::MappingItem, position, vec![key, value], None)
}

/// yaml-unist-parser's `factories/flow-mapping-item.ts`.
pub(super) fn create_flow_mapping_item(
    ctx: &mut Context<'_>,
    position: Position,
    key: NodeId,
    value: NodeId,
) -> NodeId {
    create_node(
        ctx,
        NodeKind::FlowMappingItem,
        position,
        vec![key, value],
        None,
    )
}

/// yaml-unist-parser's `factories/mapping-key.ts`.
pub(super) fn create_mapping_key(
    ctx: &mut Context<'_>,
    position: Position,
    content: Option<NodeId>,
) -> NodeId {
    create_node(
        ctx,
        NodeKind::MappingKey,
        position,
        content.into_iter().collect(),
        None,
    )
}

/// yaml-unist-parser's `factories/mapping-value.ts`.
pub(super) fn create_mapping_value(
    ctx: &mut Context<'_>,
    position: Position,
    content: Option<NodeId>,
) -> NodeId {
    create_node(
        ctx,
        NodeKind::MappingValue,
        position,
        content.into_iter().collect(),
        None,
    )
}

/// yaml-unist-parser's `factories/sequence-item.ts`.
pub(super) fn create_sequence_item(
    ctx: &mut Context<'_>,
    position: Position,
    content: Option<NodeId>,
) -> NodeId {
    create_node(
        ctx,
        NodeKind::SequenceItem,
        position,
        content.into_iter().collect(),
        None,
    )
}

/// yaml-unist-parser's `factories/flow-sequence-item.ts`.
pub(super) fn create_flow_sequence_item(
    ctx: &mut Context<'_>,
    position: Position,
    content: NodeId,
) -> NodeId {
    create_node(
        ctx,
        NodeKind::FlowSequenceItem,
        position,
        vec![content],
        None,
    )
}

/// yaml-unist-parser's `factories/flow-collection.ts`.
fn create_flow_collection(
    ctx: &mut Context<'_>,
    position: Position,
    kind: NodeKind,
    content: Content,
    children: Vec<NodeId>,
) -> NodeId {
    create_node(ctx, kind, position, children, Some(content))
}

/// yaml-unist-parser's `factories/flow-mapping.ts`.
pub(super) fn create_flow_mapping(
    ctx: &mut Context<'_>,
    position: Position,
    content: Content,
    children: Vec<NodeId>,
) -> NodeId {
    create_flow_collection(ctx, position, NodeKind::FlowMapping, content, children)
}

/// yaml-unist-parser's `factories/flow-sequence.ts`.
pub(super) fn create_flow_sequence(
    ctx: &mut Context<'_>,
    position: Position,
    content: Content,
    children: Vec<NodeId>,
) -> NodeId {
    create_flow_collection(ctx, position, NodeKind::FlowSequence, content, children)
}

/// yaml-unist-parser's `factories/block-value.ts`.
fn create_block_value(
    ctx: &mut Context<'_>,
    position: Position,
    content: Content,
    kind: NodeKind,
    indicator_comment: Option<NodeId>,
) -> NodeId {
    let id = create_node(ctx, kind, position, Vec::new(), Some(content));
    ctx.nodes[id.0].indicator_comment = indicator_comment;
    id
}

/// yaml-unist-parser's `factories/block-folded.ts`.
pub(super) fn create_block_folded(
    ctx: &mut Context<'_>,
    position: Position,
    content: Content,
    value: BlockValue,
    indicator_comment: Option<NodeId>,
) -> NodeId {
    create_block_value(
        ctx,
        position,
        content,
        NodeKind::BlockFolded(value),
        indicator_comment,
    )
}

/// yaml-unist-parser's `factories/block-literal.ts`.
pub(super) fn create_block_literal(
    ctx: &mut Context<'_>,
    position: Position,
    content: Content,
    value: BlockValue,
    indicator_comment: Option<NodeId>,
) -> NodeId {
    create_block_value(
        ctx,
        position,
        content,
        NodeKind::BlockLiteral(value),
        indicator_comment,
    )
}

/// yaml-unist-parser's `factories/quote-value.ts`.
fn create_quote_value(
    ctx: &mut Context<'_>,
    position: Position,
    content: Content,
    kind: NodeKind,
) -> NodeId {
    create_node(ctx, kind, position, Vec::new(), Some(content))
}

/// yaml-unist-parser's `factories/quote-double.ts`.
pub(super) fn create_quote_double(
    ctx: &mut Context<'_>,
    position: Position,
    content: Content,
    value: JsString,
) -> NodeId {
    create_quote_value(ctx, position, content, NodeKind::QuoteDouble(value))
}

/// yaml-unist-parser's `factories/quote-single.ts`.
pub(super) fn create_quote_single(
    ctx: &mut Context<'_>,
    position: Position,
    content: Content,
    value: JsString,
) -> NodeId {
    create_quote_value(ctx, position, content, NodeKind::QuoteSingle(value))
}
