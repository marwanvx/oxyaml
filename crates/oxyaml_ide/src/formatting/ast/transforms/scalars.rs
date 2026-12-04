use oxyaml_syntax::{Alias, JsString, Node as YamlNode, Scalar, cst, is_js_space};

use super::super::factories::{
    create_alias, create_block_folded, create_block_literal, create_plain, create_quote_double,
    create_quote_single,
};
use super::super::utils::find_last_char_index;
use super::super::{BlockValue, Chomping, Content, Position};
use super::{
    Context, NodeId, Res, TransformNodeProperties, YamlSyntaxError, check_end,
    transform_content_properties, unexpected_token,
};

/// yaml-unist-parser's `transforms/alias.ts`.
pub(super) fn transform_alias(
    node: &YamlNode,
    alias: &Alias,
    source: Option<&cst::Node<'_>>,
    ctx: &mut Context<'_>,
    props: TransformNodeProperties<'_, '_>,
) -> Res<NodeId> {
    let source = flow_scalar(node, source, cst::Ty::Alias, ctx, "alias")?;
    check_end(
        source.end.as_deref().unwrap_or_default(),
        ctx,
        "Unexpected token type in alias end",
    )?;
    let position = scalar_position(node, ctx);
    let content = transform_content_properties(node, props, ctx)?;
    Ok(create_alias(ctx, position, alias.source.clone(), content))
}

/// yaml-unist-parser's `transforms/block-folded.ts`.
pub(super) fn transform_block_folded(
    node: &YamlNode,
    scalar: &Scalar,
    source: Option<&cst::Node<'_>>,
    ctx: &mut Context<'_>,
    props: TransformNodeProperties<'_, '_>,
) -> Res<NodeId> {
    let source = block_scalar(node, source, ctx)?;
    let (position, content, value, indicator) =
        transform_ast_block_value(node, scalar, source, ctx, props)?;
    Ok(create_block_folded(
        ctx, position, content, value, indicator,
    ))
}

/// yaml-unist-parser's `transforms/block-literal.ts`.
pub(super) fn transform_block_literal(
    node: &YamlNode,
    scalar: &Scalar,
    source: Option<&cst::Node<'_>>,
    ctx: &mut Context<'_>,
    props: TransformNodeProperties<'_, '_>,
) -> Res<NodeId> {
    let source = block_scalar(node, source, ctx)?;
    let (position, content, value, indicator) =
        transform_ast_block_value(node, scalar, source, ctx, props)?;
    Ok(create_block_literal(
        ctx, position, content, value, indicator,
    ))
}

/// yaml-unist-parser's `transforms/block-value.ts`.
fn transform_ast_block_value(
    node: &YamlNode,
    scalar: &Scalar,
    source: &cst::BlockScalar<'_>,
    ctx: &mut Context<'_>,
    props: TransformNodeProperties<'_, '_>,
) -> Res<(Position, Content, BlockValue, Option<NodeId>)> {
    let mut header = None;
    let mut indicator_comment = None;
    for prop in &source.props {
        match prop {
            cst::Prop::Tok(token) => match token.ty {
                cst::Ty::Space | cst::Ty::Newline => {}
                cst::Ty::Comment => indicator_comment = Some(ctx.transform_comment(token)),
                cst::Ty::BlockScalarHeader => header = Some(token.source),
                _ => {
                    return Err(unexpected_token(
                        ctx,
                        token,
                        "Unexpected token type in block value end",
                    ));
                }
            },
            cst::Prop::Node(token) => {
                return Err(YamlSyntaxError::transform(
                    ctx,
                    super::source_offset(token),
                    "Unexpected token type in block value end",
                ));
            }
        }
    }

    let header = header.ok_or_else(|| {
        YamlSyntaxError::transform(ctx, source.offset, "Expected block scalar header token")
    })?;
    let (chomping, indent) = parse_header(header);
    let position = scalar_position(node, ctx);
    let content = transform_content_properties(node, props, ctx)?;
    let value = scalar_source(node, scalar, ctx)?;
    Ok((
        position,
        content,
        BlockValue {
            chomping,
            indent,
            value,
        },
        indicator_comment,
    ))
}

/// yaml-unist-parser's `parseHeader` in `transforms/block-value.ts`.
fn parse_header(header: &str) -> (Chomping, Option<u8>) {
    let without_suffix = header.strip_suffix(['+', '-']).unwrap_or(header);
    let digits = without_suffix.trim_end_matches(|ch: char| ch.is_ascii_digit());
    let indent = without_suffix[digits.len()..].parse().ok();
    let sign = header
        .as_bytes()
        .last()
        .filter(|&&b| matches!(b, b'+' | b'-'))
        .or_else(|| digits.as_bytes().last());
    let chomping = match sign {
        Some(b'+') => Chomping::Keep,
        Some(b'-') => Chomping::Strip,
        _ => Chomping::Clip,
    };
    (chomping, indent)
}

/// yaml-unist-parser's `transforms/plain.ts`.
pub(super) fn transform_plain(
    node: &YamlNode,
    scalar: &Scalar,
    source: Option<&cst::Node<'_>>,
    ctx: &mut Context<'_>,
    props: TransformNodeProperties<'_, '_>,
) -> Res<NodeId> {
    if node.range.start == node.range.value_end {
        let index = find_last_char_index(ctx.text, node.range.start.into(), |ch| !is_js_space(ch))
            .unwrap_or(0);
        let position = ctx.transform_range(index, index);
        let content = transform_content_properties(node, props, ctx)?;
        return Ok(create_plain(
            ctx,
            position,
            JsString::Valid(String::new()),
            content,
        ));
    }

    let source = flow_scalar(node, source, cst::Ty::Scalar, ctx, "plain scalar")?;
    check_end(
        source.end.as_deref().unwrap_or_default(),
        ctx,
        "Unexpected token type in plain scalar end",
    )?;
    let position = scalar_position(node, ctx);
    let content = transform_content_properties(node, props, ctx)?;
    let value = scalar_source(node, scalar, ctx)?;
    Ok(create_plain(ctx, position, value, content))
}

/// yaml-unist-parser's `transforms/quote-double.ts`.
pub(super) fn transform_quote_double(
    node: &YamlNode,
    scalar: &Scalar,
    source: Option<&cst::Node<'_>>,
    ctx: &mut Context<'_>,
    props: TransformNodeProperties<'_, '_>,
) -> Res<NodeId> {
    let source = flow_scalar(
        node,
        source,
        cst::Ty::DoubleQuotedScalar,
        ctx,
        "double-quoted scalar",
    )?;
    let (position, content, value) = transform_ast_quote_value(node, scalar, source, ctx, props)?;
    Ok(create_quote_double(ctx, position, content, value))
}

/// yaml-unist-parser's `transforms/quote-single.ts`.
pub(super) fn transform_quote_single(
    node: &YamlNode,
    scalar: &Scalar,
    source: Option<&cst::Node<'_>>,
    ctx: &mut Context<'_>,
    props: TransformNodeProperties<'_, '_>,
) -> Res<NodeId> {
    let source = flow_scalar(
        node,
        source,
        cst::Ty::SingleQuotedScalar,
        ctx,
        "single-quoted scalar",
    )?;
    let (position, content, value) = transform_ast_quote_value(node, scalar, source, ctx, props)?;
    Ok(create_quote_single(ctx, position, content, value))
}

/// yaml-unist-parser's `transforms/quote-value.ts`.
fn transform_ast_quote_value(
    node: &YamlNode,
    scalar: &Scalar,
    source: &cst::Scalar<'_>,
    ctx: &mut Context<'_>,
    props: TransformNodeProperties<'_, '_>,
) -> Res<(Position, Content, JsString)> {
    check_end(
        source.end.as_deref().unwrap_or_default(),
        ctx,
        "Unexpected token type in quote value end",
    )?;
    let position = scalar_position(node, ctx);
    let content = transform_content_properties(node, props, ctx)?;
    Ok((position, content, scalar_source(node, scalar, ctx)?))
}

fn flow_scalar<'a, 't>(
    node: &YamlNode,
    source: Option<&'a cst::Node<'t>>,
    ty: cst::Ty,
    ctx: &Context<'_>,
    label: &str,
) -> Res<&'a cst::Scalar<'t>> {
    match source {
        Some(cst::Node::Scalar(source)) if source.ty == ty => Ok(source),
        _ => Err(YamlSyntaxError::transform(
            ctx,
            node.range.start.into(),
            format!("Expected {label} srcToken"),
        )),
    }
}

fn block_scalar<'a, 't>(
    node: &YamlNode,
    source: Option<&'a cst::Node<'t>>,
    ctx: &Context<'_>,
) -> Res<&'a cst::BlockScalar<'t>> {
    match source {
        Some(cst::Node::BlockScalar(source)) => Ok(source),
        _ => Err(YamlSyntaxError::transform(
            ctx,
            node.range.start.into(),
            "Expected block scalar srcToken",
        )),
    }
}

fn scalar_position(node: &YamlNode, ctx: &Context<'_>) -> Position {
    ctx.transform_range(node.range.start.into(), node.range.value_end.into())
}

fn scalar_source(node: &YamlNode, scalar: &Scalar, ctx: &Context<'_>) -> Res<JsString> {
    scalar.source.as_deref().cloned().ok_or_else(|| {
        YamlSyntaxError::transform(
            ctx,
            node.range.start.into(),
            "Expected composed scalar source",
        )
    })
}
