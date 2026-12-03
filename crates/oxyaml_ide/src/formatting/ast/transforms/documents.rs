use oxyaml_syntax::{YamlDocument, cst, is_js_space, js_trim};

use super::super::factories::{
    create_directive, create_document, create_document_body, create_document_head, create_position,
};
use super::super::utils::{find_char_index, get_point_text, maybe_content_property_token};
use super::{
    Context, NodeId, Res, TransformNodeProperties, YamlSyntaxError, check_end, tokens,
    transform_node, unexpected_token,
};

/// yaml-unist-parser's `transforms/documents.ts`.
struct DocumentData<'a, 't> {
    tokens_before_body: Vec<&'a cst::Node<'t>>,
    cst_node: Option<&'a cst::Document<'t>>,
    node: &'a YamlDocument,
    tokens_after_body: Vec<cst::Tok<'t>>,
    document_end: Option<&'a cst::DocEnd<'t>>,
}

/// yaml-unist-parser's `transforms/documents.ts`.
pub(in super::super) fn transform_documents(
    parsed_documents: &[YamlDocument],
    cst_tokens: &[cst::Node<'_>],
    ctx: &mut Context<'_>,
) -> Res<Vec<NodeId>> {
    if parsed_documents.is_empty() {
        return Ok(Vec::new());
    }

    let mut documents: Vec<DocumentData<'_, '_>> = Vec::new();
    let mut buffer_comments = Vec::new();
    let mut tokens_before_body = Vec::new();
    for token in cst_tokens {
        match token {
            cst::Node::Document(cst_node) => {
                let node = parsed_documents
                    .get(documents.len())
                    .ok_or_else(|| unexpected_document_token(ctx, cst_node.offset, "document"))?;
                tokens_before_body.append(&mut buffer_comments);
                documents.push(DocumentData {
                    tokens_before_body: std::mem::take(&mut tokens_before_body),
                    cst_node: Some(cst_node),
                    node,
                    tokens_after_body: Vec::new(),
                    document_end: None,
                });
            }
            cst::Node::Source(t) if t.ty == cst::Ty::Comment => buffer_comments.push(token),
            cst::Node::Directive { .. } => {
                tokens_before_body.append(&mut buffer_comments);
                tokens_before_body.push(token);
            }
            cst::Node::DocEnd(end) => {
                let document = documents
                    .last_mut()
                    .filter(|data| data.document_end.is_none())
                    .ok_or_else(|| unexpected_document_token(ctx, end.offset, "doc-end"))?;
                document
                    .tokens_after_body
                    .extend(buffer_comments.drain(..).filter_map(comment_token));
                document.document_end = Some(end);
            }
            _ => {}
        }
    }

    if let Some(first) = tokens_before_body.first() {
        let ty = if matches!(first, cst::Node::Directive { .. }) {
            "directive"
        } else {
            "comment"
        };
        return Err(unexpected_document_token(
            ctx,
            super::source_offset(first),
            ty,
        ));
    }

    if !buffer_comments.is_empty() {
        if let Some(document) = documents.last_mut() {
            document
                .tokens_after_body
                .extend(buffer_comments.into_iter().filter_map(comment_token));
        } else if let Some(node) = parsed_documents.first() {
            documents.push(DocumentData {
                tokens_before_body: buffer_comments,
                cst_node: None,
                node,
                tokens_after_body: Vec::new(),
                document_end: None,
            });
        }
    }

    documents
        .iter()
        .map(|document| transform_document(document, ctx))
        .collect()
}

fn comment_token<'t>(node: &cst::Node<'t>) -> Option<cst::Tok<'t>> {
    match node {
        cst::Node::Source(token) if token.ty == cst::Ty::Comment => Some(*token),
        _ => None,
    }
}

fn unexpected_document_token(ctx: &Context<'_>, offset: usize, ty: &str) -> YamlSyntaxError {
    YamlSyntaxError::transform(
        ctx,
        offset,
        format!(
            "Unexpected '{ty}' token at {}",
            get_point_text(ctx.transform_offset(offset))
        ),
    )
}

/// yaml-unist-parser's `transforms/document.ts`.
fn transform_document(data: &DocumentData<'_, '_>, ctx: &mut Context<'_>) -> Res<NodeId> {
    let (head, tokens_before_body, doc_start) = transform_document_head(data, ctx);
    let (body, end, trailing_comment) =
        transform_document_body(doc_start.as_ref(), &tokens_before_body, data, ctx)?;
    let position = create_position(ctx.position(head).start, end);
    Ok(create_document(
        ctx,
        position,
        doc_start.is_some(),
        data.document_end.is_some(),
        head,
        body,
        trailing_comment,
    ))
}

/// yaml-unist-parser's `transforms/document-head.ts`.
fn transform_document_head<'t>(
    data: &DocumentData<'_, 't>,
    ctx: &mut Context<'_>,
) -> (NodeId, Vec<cst::Tok<'t>>, Option<cst::Tok<'t>>) {
    let (directives, mut end_comment_candidates) =
        categorize_head_nodes(&data.tokens_before_body, ctx);
    let mut between_tokens = Vec::new();
    let mut doc_start = None;
    if let Some(cst_node) = data.cst_node {
        for token in tokens(&cst_node.start) {
            between_tokens.push(*token);
            if doc_start.is_none() && token.ty == cst::Ty::DocStart {
                for comment in between_tokens
                    .drain(..)
                    .filter(|token| token.ty == cst::Ty::Comment)
                {
                    end_comment_candidates.push(ctx.transform_comment(&comment));
                }
                doc_start = Some(*token);
            }
        }
    }

    let position = get_head_position(&directives, data.node, doc_start.as_ref(), ctx);
    let mut trailing_comment = None;
    if doc_start.is_some()
        && let Some(first) = between_tokens.first()
        && first.ty == cst::Ty::Comment
        && ctx.transform_offset(first.offset).line == position.end.line
    {
        trailing_comment = Some(ctx.transform_comment(first));
        between_tokens.remove(0);
    }
    let end_comments = if doc_start.is_some() {
        end_comment_candidates
    } else {
        Vec::new()
    };
    let head = create_document_head(ctx, position, directives, end_comments, trailing_comment);
    (head, between_tokens, doc_start)
}

/// yaml-unist-parser's `categorizeNodes` in `transforms/document-head.ts`.
fn categorize_head_nodes(
    tokens_before_body: &[&cst::Node<'_>],
    ctx: &mut Context<'_>,
) -> (Vec<NodeId>, Vec<NodeId>) {
    let mut directives: Vec<NodeId> = Vec::new();
    let mut end_comment_candidates = Vec::new();
    for token in tokens_before_body {
        match token {
            cst::Node::Source(token) if token.ty == cst::Ty::Comment => {
                let comment = ctx.transform_comment(token);
                let position = ctx.position(comment);
                if let Some(&last) = directives.last()
                    && ctx.position(last).end.line == position.start.line
                    && ctx.nodes[last.0].trailing_comment.is_none()
                {
                    ctx.nodes[last.0].trailing_comment = Some(comment);
                    ctx.nodes[last.0].position.end = position.end;
                } else {
                    end_comment_candidates.push(comment);
                }
            }
            cst::Node::Directive { offset, source } => {
                directives.push(transform_directive(*offset, source, ctx));
                end_comment_candidates.clear();
            }
            _ => {}
        }
    }
    (directives, end_comment_candidates)
}

/// yaml-unist-parser's `getPosition` in `transforms/document-head.ts`.
fn get_head_position(
    directives: &[NodeId],
    document: &YamlDocument,
    doc_start: Option<&cst::Tok<'_>>,
    ctx: &Context<'_>,
) -> super::super::Position {
    let (mut start, end) = if let Some(token) = doc_start {
        (token.offset, token.offset + token.source.len())
    } else {
        let offset = document
            .contents
            .as_ref()
            .map_or(document.range.start, |node| node.range.start);
        (offset.into(), offset.into())
    };
    if let Some(&directive) = directives.first() {
        start = ctx.position(directive).start.byte;
    }
    ctx.transform_range(start, end)
}

/// yaml-unist-parser's `transforms/document-body.ts`.
fn transform_document_body(
    doc_start: Option<&cst::Tok<'_>>,
    tokens_before_body: &[cst::Tok<'_>],
    data: &DocumentData<'_, '_>,
    ctx: &mut Context<'_>,
) -> Res<(NodeId, super::super::Point, Option<NodeId>)> {
    let (trailing_comment, end_comments) = categorize_body_nodes(tokens_before_body, data, ctx)?;
    let content = if let Some(node) = data.node.contents.as_ref().filter(|node| {
        node.range.start < node.range.value_end
            || tokens_before_body
                .iter()
                .any(|token| matches!(token.ty, cst::Ty::Tag | cst::Ty::Anchor))
    }) {
        let source = data.cst_node.and_then(|cst| cst.value.as_deref());
        Some(transform_node(
            node,
            source,
            ctx,
            TransformNodeProperties {
                tokens: tokens_before_body,
                depth: 0,
            },
        )?)
    } else {
        check_end(
            tokens_before_body,
            ctx,
            "Unexpected token type in empty document body",
        )?;
        None
    };
    let (position, document_end_point) = get_body_position(doc_start, data, content, ctx);
    Ok((
        create_document_body(ctx, position, content, end_comments),
        document_end_point,
        trailing_comment,
    ))
}

/// yaml-unist-parser's `categorizeNodes` in `transforms/document-body.ts`.
fn categorize_body_nodes(
    tokens_before_body: &[cst::Tok<'_>],
    data: &DocumentData<'_, '_>,
    ctx: &mut Context<'_>,
) -> Res<(Option<NodeId>, Vec<NodeId>)> {
    let mut end_comments = Vec::new();
    let mut trailing_comment = None;
    for token in tokens_before_body {
        if !maybe_content_property_token(token) {
            return Err(unexpected_token(ctx, token, "Unexpected token type"));
        }
    }
    check_end(&data.tokens_after_body, ctx, "Unexpected token type")?;
    let doc_end_point = data
        .document_end
        .map(|token| ctx.transform_offset(token.offset));
    if let Some(cst_node) = data.cst_node {
        let end = cst_node.end.as_deref().unwrap_or_default();
        let marker_end = data
            .document_end
            .and_then(|marker| marker.end.as_deref())
            .unwrap_or_default();
        for token in tokens(end).chain(tokens(marker_end)) {
            if token.ty != cst::Ty::Comment {
                return Err(unexpected_token(ctx, token, "Unexpected token type"));
            }
            let comment = ctx.transform_comment(token);
            let start = ctx.position(comment).start;
            if let Some(doc_end) = doc_end_point {
                if start.line == doc_end.line {
                    if trailing_comment.replace(comment).is_some() {
                        return Err(YamlSyntaxError::transform(
                            ctx,
                            start.byte,
                            format!(
                                "Unexpected multiple document trailing comments at {}",
                                get_point_text(start)
                            ),
                        ));
                    }
                } else if start.line < doc_end.line {
                    end_comments.push(comment);
                }
            } else {
                end_comments.push(comment);
            }
        }
    }
    Ok((trailing_comment, end_comments))
}

/// yaml-unist-parser's `getPosition` in `transforms/document-body.ts`.
fn get_body_position(
    doc_start: Option<&cst::Tok<'_>>,
    data: &DocumentData<'_, '_>,
    content: Option<NodeId>,
    ctx: &Context<'_>,
) -> (super::super::Position, super::super::Point) {
    let mut end = data.document_end.map_or_else(
        || {
            find_char_index(ctx.text, data.node.range.end.into(), |ch| !is_js_space(ch))
                .unwrap_or(ctx.text.len())
        },
        |marker| marker.offset.saturating_sub(1),
    );
    if end > 0 && ctx.text.as_bytes().get(end - 1) == Some(&b'\r') {
        end -= 1;
    }
    let mut start = content.map_or(end, |content| ctx.position(content).start.byte);
    if let Some(token) = doc_start {
        let doc_start_end = token.offset + token.source.len() + 1;
        if start < doc_start_end && doc_start_end <= end {
            start = doc_start_end;
        }
    }
    let position = ctx.transform_range(start, end);
    let document_end = data.document_end.map_or(position.end, |marker| {
        ctx.transform_offset(marker.offset + marker.source.len())
    });
    (position, document_end)
}

/// yaml-unist-parser's `transforms/directive.ts`.
fn transform_directive(offset: usize, source: &str, ctx: &mut Context<'_>) -> NodeId {
    let mut parts = js_trim(source)
        .split([' ', '\t'])
        .filter(|part| !part.is_empty());
    let name = parts.next().unwrap_or("");
    let position = ctx.transform_range(offset, offset + source.len());
    create_directive(
        ctx,
        position,
        name.strip_prefix('%').unwrap_or(name).to_owned(),
        parts.map(str::to_owned).collect(),
    )
}
