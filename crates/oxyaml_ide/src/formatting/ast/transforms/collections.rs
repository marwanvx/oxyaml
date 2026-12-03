use oxyaml_syntax::{FlowToken, Map, Node as YamlNode, NodeKind as YamlKind, Pair, cst};

use super::super::Position;
use super::super::factories::{
    create_empty_position, create_flow_mapping, create_flow_mapping_item, create_flow_sequence,
    create_flow_sequence_item, create_mapping, create_mapping_item, create_mapping_key,
    create_mapping_value, create_position, create_sequence, create_sequence_item,
};
use super::super::utils::{get_last, maybe_content_property_token};
use super::{
    Context, NodeId, Res, TransformNodeProperties, YamlSyntaxError, check_end, extract_comments,
    is_empty_node, source_offset, tokens, transform_content_properties, transform_node,
    unexpected_token,
};

type CreateItem = fn(&mut Context<'_>, Position, NodeId, NodeId) -> NodeId;

/// yaml-unist-parser's `transforms/pair.ts`.
fn transform_pair<'t>(
    pair: &Pair,
    src_item: &cst::Item<'t>,
    pair_source: PairSource<'_, 't>,
    ctx: &mut Context<'_>,
    create_node: CreateItem,
    depth: usize,
) -> Res<NodeId> {
    let mut key_prop_tokens = Vec::new();
    let mut explicit_key_ind_token = None;
    for token in tokens(&src_item.start) {
        if maybe_content_property_token(token) {
            key_prop_tokens.push(*token);
        } else if token.ty == cst::Ty::ExplicitKeyInd {
            explicit_key_ind_token = Some(token);
        } else if token.ty != cst::Ty::Comma {
            return Err(unexpected_token(
                ctx,
                token,
                "Unexpected token type in collection item start",
            ));
        }
    }

    let mut value_prop_tokens = Vec::new();
    let mut map_value_ind_token = None;
    for token in tokens(src_item.sep.as_deref().unwrap_or_default()) {
        if maybe_content_property_token(token) {
            value_prop_tokens.push(*token);
        } else if token.ty == cst::Ty::MapValueInd {
            map_value_ind_token = Some(token);
        } else {
            return Err(unexpected_token(
                ctx,
                token,
                "Unexpected token type in collection item sep",
            ));
        }
    }

    let source_key = key_node(src_item);
    let source_value = src_item.value.as_deref();
    let key_start = explicit_key_ind_token
        .map(|t| t.offset)
        .or_else(|| source_key.map(source_offset))
        .or_else(|| map_value_ind_token.map(|t| t.offset))
        .or_else(|| source_value.map(source_offset))
        .ok_or_else(|| {
            YamlSyntaxError::transform(
                ctx,
                pair.key.range.start.into(),
                "Expected key or value token",
            )
        })?;
    let key_end = if source_key.is_some() {
        pair.key.range.value_end.into()
    } else {
        explicit_key_ind_token.map_or(key_start, |t| t.offset + t.source.len())
    };
    let value_range = pair.value.as_ref().map(|value| {
        let start = map_value_ind_token
            .map(|t| t.offset)
            .or_else(|| source_value.map(source_offset))
            .unwrap_or_else(|| value.range.start.into());
        let end = if source_value.is_some() {
            value.range.value_end.into()
        } else {
            map_value_ind_token.map_or(start, |t| t.offset + t.source.len())
        };
        (start, end)
    });

    transform_ast_pair(
        pair,
        ctx,
        create_node,
        PairData {
            source: pair_source.key,
            props: TransformNodeProperties {
                tokens: &key_prop_tokens,
                depth,
            },
            range: Some((key_start, key_end)),
        },
        PairData {
            source: pair_source.value,
            props: TransformNodeProperties {
                tokens: &value_prop_tokens,
                depth,
            },
            range: value_range,
        },
    )
}

#[derive(Clone, Copy)]
struct PairData<'a, 't> {
    source: Option<&'a cst::Node<'t>>,
    props: TransformNodeProperties<'a, 't>,
    range: Option<(usize, usize)>,
}

/// yaml-unist-parser's `transformAstPair` in `transforms/pair.ts`.
fn transform_ast_pair(
    pair: &Pair,
    ctx: &mut Context<'_>,
    create_node: CreateItem,
    key: PairData<'_, '_>,
    value: PairData<'_, '_>,
) -> Res<NodeId> {
    if pair.key.as_scalar().is_some_and(|key| key.style.is_none()) {
        return Err(YamlSyntaxError::transform(
            ctx,
            pair.key.range.start.into(),
            "Expected parsed pair key range",
        ));
    }
    let mut key_content = None;
    if is_empty_node(Some(&pair.key), key.props) {
        extract_comments(key.props.tokens, ctx);
    } else {
        key_content = Some(transform_node(&pair.key, key.source, ctx, key.props)?);
    }

    let mut value_content = None;
    if let Some(node) = pair
        .value
        .as_ref()
        .filter(|node| !is_empty_node(Some(node), value.props))
    {
        value_content = Some(transform_node(node, value.source, ctx, value.props)?);
    } else {
        extract_comments(value.props.tokens, ctx);
    }

    let (key_start, key_end) = key.range.ok_or_else(|| {
        YamlSyntaxError::transform(
            ctx,
            pair.key.range.start.into(),
            "Expected mapping key range",
        )
    })?;
    let key_end = key_content.map_or(key_end, |id| ctx.position(id).end.byte);
    let key_position = ctx.transform_range(key_start, key_end);
    let mapping_key = create_mapping_key(ctx, key_position, key_content);

    let mapping_value = match (value_content, value.range) {
        (Some(id), range) => {
            let position = ctx.position(id);
            let start = range.map_or(position.start, |(start, _)| ctx.transform_offset(start));
            create_mapping_value(ctx, create_position(start, position.end), Some(id))
        }
        (None, Some((start, _))) => {
            create_mapping_value(ctx, ctx.transform_range(start, start + 1), None)
        }
        (None, None) => create_mapping_value(ctx, create_empty_position(key_position.end), None),
    };
    let position = create_position(key_position.start, ctx.position(mapping_value).end);
    Ok(create_node(ctx, position, mapping_key, mapping_value))
}

/// yaml-unist-parser's `transforms/map.ts`.
pub(super) fn transform_map(
    node: &YamlNode,
    map: &Map,
    source: Option<&cst::Node<'_>>,
    ctx: &mut Context<'_>,
    props: TransformNodeProperties<'_, '_>,
) -> Res<NodeId> {
    let Some(cst::Node::BlockMap(source)) = source else {
        return Err(YamlSyntaxError::transform(
            ctx,
            node.range.start.into(),
            "Expected block mapping srcToken",
        ));
    };
    let mut items = Vec::with_capacity(map.items.len());
    for (index, pair) in map.items.iter().enumerate() {
        let source = collection_item(&source.items, index, node, ctx)?;
        items.push(transform_pair(
            pair,
            source,
            PairSource::from_item(source),
            ctx,
            create_mapping_item,
            props.depth + 1,
        )?);
    }
    extra_items(&source.items, items.len(), ctx, false)?;
    let position = collection_position(&items, node, ctx)?;
    let content = transform_content_properties(node, props, ctx)?;
    Ok(create_mapping(ctx, position, content, items))
}

#[derive(Clone, Copy)]
pub(super) enum SeqItems<'a> {
    Nodes(&'a [YamlNode]),
    Pairs(&'a [Pair]),
}

#[derive(Clone, Copy)]
enum ItemNode<'a> {
    Node(&'a YamlNode),
    Pair(&'a Pair),
}

impl<'a> SeqItems<'a> {
    fn len(self) -> usize {
        match self {
            Self::Nodes(items) => items.len(),
            Self::Pairs(items) => items.len(),
        }
    }

    fn iter(self) -> impl Iterator<Item = ItemNode<'a>> {
        let (nodes, pairs) = match self {
            Self::Nodes(nodes) => (nodes, &[][..]),
            Self::Pairs(pairs) => (&[][..], pairs),
        };
        nodes
            .iter()
            .map(ItemNode::Node)
            .chain(pairs.iter().map(ItemNode::Pair))
    }
}

/// yaml-unist-parser's `transforms/seq.ts`.
pub(super) fn transform_seq(
    node: &YamlNode,
    seq: SeqItems<'_>,
    source: Option<&cst::Node<'_>>,
    ctx: &mut Context<'_>,
    props: TransformNodeProperties<'_, '_>,
) -> Res<NodeId> {
    let Some(cst::Node::BlockSeq(source)) = source else {
        return Err(YamlSyntaxError::transform(
            ctx,
            node.range.start.into(),
            "Expected block sequence srcToken",
        ));
    };
    let mut items = Vec::with_capacity(seq.len());
    for (index, item) in seq.iter().enumerate() {
        let source = collection_item(&source.items, index, node, ctx)?;
        let mut prop_tokens = Vec::new();
        let mut seq_item_ind_token = None;
        for token in tokens(&source.start) {
            if maybe_content_property_token(token) {
                prop_tokens.push(*token);
            } else if token.ty == cst::Ty::SeqItemInd {
                seq_item_ind_token = Some(token);
            } else {
                return Err(unexpected_token(
                    ctx,
                    token,
                    "Unexpected token type in sequence item start",
                ));
            }
        }

        let child = transform_item_value(
            item,
            source.value.as_deref(),
            ctx,
            TransformNodeProperties {
                tokens: &prop_tokens,
                depth: props.depth + 1,
            },
        )?;
        let position = match (seq_item_ind_token, child) {
            (Some(indicator), child) => create_position(
                ctx.transform_offset(indicator.offset),
                child.map_or_else(
                    || ctx.transform_offset(indicator.offset + indicator.source.len()),
                    |id| ctx.position(id).end,
                ),
            ),
            (None, Some(child)) => ctx.position(child),
            (None, None) => {
                return Err(YamlSyntaxError::transform(
                    ctx,
                    node.range.start.into(),
                    "Expected sequence item indicator",
                ));
            }
        };
        items.push(create_sequence_item(ctx, position, child));
    }
    extra_items(&source.items, items.len(), ctx, false)?;
    let position = collection_position(&items, node, ctx)?;
    let content = transform_content_properties(node, props, ctx)?;
    Ok(create_sequence(ctx, position, content, items))
}

/// yaml-unist-parser's `transformItemValue` in `transforms/seq.ts`.
fn transform_item_value(
    item: ItemNode<'_>,
    source: Option<&cst::Node<'_>>,
    ctx: &mut Context<'_>,
    props: TransformNodeProperties<'_, '_>,
) -> Res<Option<NodeId>> {
    match item {
        ItemNode::Node(item) => {
            if is_empty_node(Some(item), props) {
                extract_comments(props.tokens, ctx);
                Ok(None)
            } else {
                transform_node(item, source, ctx, props).map(Some)
            }
        }
        ItemNode::Pair(pair) => {
            let source = pair_collection_item(source).ok_or_else(|| {
                YamlSyntaxError::transform(
                    ctx,
                    pair.key.range.start.into(),
                    "Expected sequence pair srcToken",
                )
            })?;
            let mapping_item = transform_pair(
                pair,
                source,
                PairSource::from_item(source),
                ctx,
                create_mapping_item,
                props.depth,
            )?;
            let position = ctx.position(mapping_item);
            let content = transform_content_properties(&pair.key, props, ctx)?;
            Ok(Some(create_mapping(
                ctx,
                position,
                content,
                vec![mapping_item],
            )))
        }
    }
}

/// yaml-unist-parser's `transforms/flow-map.ts`.
pub(super) fn transform_flow_map(
    node: &YamlNode,
    map: &Map,
    source: Option<&cst::Node<'_>>,
    ctx: &mut Context<'_>,
    props: TransformNodeProperties<'_, '_>,
) -> Res<NodeId> {
    let Some(cst::Node::Flow(source)) = source else {
        return Err(YamlSyntaxError::transform(
            ctx,
            node.range.start.into(),
            "Expected flow-collection CST node for flow map",
        ));
    };
    let mut items = Vec::with_capacity(map.items.len());
    for (index, pair) in map.items.iter().enumerate() {
        let source = collection_item(&source.items, index, node, ctx)?;
        items.push(transform_pair(
            pair,
            source,
            PairSource::from_item(source),
            ctx,
            create_flow_mapping_item,
            props.depth + 1,
        )?);
    }
    extra_items(&source.items, items.len(), ctx, true)?;
    let end = flow_end(source, ctx, cst::Ty::FlowMapEnd, "flow map")?;
    let position = ctx.transform_range(source.start.offset, end);
    let content = transform_content_properties(node, props, ctx)?;
    Ok(create_flow_mapping(ctx, position, content, items))
}

/// yaml-unist-parser's `transforms/flow-seq.ts`.
pub(super) fn transform_flow_seq(
    node: &YamlNode,
    seq: SeqItems<'_>,
    source: Option<&cst::Node<'_>>,
    ctx: &mut Context<'_>,
    props: TransformNodeProperties<'_, '_>,
) -> Res<NodeId> {
    let Some(cst::Node::Flow(source)) = source else {
        return Err(YamlSyntaxError::transform(
            ctx,
            node.range.start.into(),
            "Expected flow-collection CST node for flow sequence",
        ));
    };
    let mut items = Vec::with_capacity(seq.len());
    for (index, item) in seq.iter().enumerate() {
        let source = collection_item(&source.items, index, node, ctx)?;
        let child = match item {
            ItemNode::Node(item) => {
                if let Some(pair) = is_block_mapping_of_immediate_child_of_flow_sequence(item) {
                    transform_pair(
                        pair,
                        source,
                        PairSource::from_item(source),
                        ctx,
                        create_flow_mapping_item,
                        props.depth + 1,
                    )?
                } else {
                    let mut prop_tokens = Vec::new();
                    for token in tokens(&source.start) {
                        if maybe_content_property_token(token) {
                            prop_tokens.push(*token);
                        } else if token.ty != cst::Ty::Comma {
                            return Err(unexpected_token(
                                ctx,
                                token,
                                "Unexpected token type in sequence item start",
                            ));
                        }
                    }
                    let node = transform_node(
                        item,
                        source.value.as_deref(),
                        ctx,
                        TransformNodeProperties {
                            tokens: &prop_tokens,
                            depth: props.depth + 1,
                        },
                    )?;
                    create_flow_sequence_item(ctx, ctx.position(node), node)
                }
            }
            ItemNode::Pair(pair) => {
                let value = source.value.as_deref();
                let pair_source = if let Some(nested) = pair_collection_item(value) {
                    PairSource::from_item(nested)
                } else if key_node(source).is_some() || source.sep.is_some() {
                    PairSource::from_item(source)
                } else {
                    PairSource {
                        key: value,
                        value: None,
                    }
                };
                transform_pair(
                    pair,
                    source,
                    pair_source,
                    ctx,
                    create_flow_mapping_item,
                    props.depth + 1,
                )?
            }
        };
        items.push(child);
    }
    extra_items(&source.items, items.len(), ctx, true)?;
    let end = flow_end(source, ctx, cst::Ty::FlowSeqEnd, "flow seq")?;
    let position = ctx.transform_range(source.start.offset, end);
    let content = transform_content_properties(node, props, ctx)?;
    Ok(create_flow_sequence(ctx, position, content, items))
}

/// yaml-unist-parser's `isBlockMappingOfImmediateChildOfFlowSequence` in `transforms/flow-seq.ts`.
fn is_block_mapping_of_immediate_child_of_flow_sequence(node: &YamlNode) -> Option<&Pair> {
    if let YamlKind::Map(map) = &node.kind
        && map.flow_token() == FlowToken::None
        && let [pair] = map.items.as_slice()
    {
        return Some(pair);
    }
    None
}

#[derive(Clone, Copy)]
struct PairSource<'a, 't> {
    key: Option<&'a cst::Node<'t>>,
    value: Option<&'a cst::Node<'t>>,
}

impl<'a, 't> PairSource<'a, 't> {
    fn from_item(item: &'a cst::Item<'t>) -> Self {
        Self {
            key: key_node(item),
            value: item.value.as_deref(),
        }
    }
}

fn key_node<'a, 't>(item: &'a cst::Item<'t>) -> Option<&'a cst::Node<'t>> {
    match &item.key {
        cst::Key::Node(node) => Some(node),
        _ => None,
    }
}

/// The source of a pair retained by eemeli/yaml's `schema/yaml-1.1/pairs.js`.
fn pair_collection_item<'a, 't>(node: Option<&'a cst::Node<'t>>) -> Option<&'a cst::Item<'t>> {
    match node {
        Some(cst::Node::BlockMap(map)) => map.items.first(),
        Some(cst::Node::Flow(map)) if map.start.ty == cst::Ty::FlowMapStart => map.items.first(),
        _ => None,
    }
}

fn collection_item<'a, 't>(
    items: &'a [cst::Item<'t>],
    index: usize,
    node: &YamlNode,
    ctx: &Context<'_>,
) -> Res<&'a cst::Item<'t>> {
    items.get(index).ok_or_else(|| {
        YamlSyntaxError::transform(
            ctx,
            node.range.start.into(),
            "Expected collection item srcToken",
        )
    })
}

/// Extra comment-only items from yaml-unist-parser's `transforms/{map,seq,flow-map,flow-seq}.ts`.
fn extra_items(items: &[cst::Item<'_>], from: usize, ctx: &mut Context<'_>, flow: bool) -> Res<()> {
    for item in items.iter().skip(from) {
        if flow {
            for token in extract_comments(&item.start, ctx) {
                if token.ty != cst::Ty::Comma {
                    return Err(unexpected_token(
                        ctx,
                        token,
                        "Unexpected token type in collection item start",
                    ));
                }
            }
        } else {
            check_end(
                &item.start,
                ctx,
                "Unexpected token type in collection item start",
            )?;
        }
    }
    Ok(())
}

fn collection_position(items: &[NodeId], node: &YamlNode, ctx: &Context<'_>) -> Res<Position> {
    let (Some(&first), Some(&last)) = (items.first(), get_last(items)) else {
        return Err(YamlSyntaxError::transform(
            ctx,
            node.range.start.into(),
            "Expected nonempty block collection",
        ));
    };
    Ok(create_position(
        ctx.position(first).start,
        ctx.position(last).end,
    ))
}

/// Closing tokens from yaml-unist-parser's `transforms/{flow-map,flow-seq}.ts`.
fn flow_end(
    source: &cst::FlowCollection<'_>,
    ctx: &mut Context<'_>,
    ty: cst::Ty,
    label: &str,
) -> Res<usize> {
    let mut end = None;
    for token in extract_comments(&source.end, ctx) {
        if token.ty != ty {
            return Err(unexpected_token(
                ctx,
                token,
                &format!("Unexpected token type in {label} end"),
            ));
        }
        end = Some(token.offset + token.source.len());
    }
    end.ok_or_else(|| {
        YamlSyntaxError::transform(
            ctx,
            source.start.offset,
            format!("Expected {} token", ty.as_str()),
        )
    })
}
