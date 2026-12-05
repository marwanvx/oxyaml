use std::collections::{HashMap, HashSet};

use oxyaml_syntax::is_js_space;

use super::FormatOptions;
use super::ast::{Ast, Chomping, Node, NodeId, NodeKind};
use super::doc::{
    BREAK_PARENT, Doc, GroupId, GroupOptions, LINE, hardline, join, join_parts, line_suffix,
    literalline, mark_as_root, replace_end_of_line,
};
use super::path::{AstPath, Field, resolve_field};
use super::print::block::print_block;
use super::print::flow_mapping_sequence::print_flow_mapping;
use super::print::mapping_item::print_mapping_item;
use super::print::misc::{
    align_with_spaces, mark_next_empty_line_printed, print_next_empty_line,
    should_print_end_comments,
};
use super::utilities::{
    ends_with_block_with_trailing_whitespace, get_flow_scalar_line_contents,
    get_last_descendant_node, has_end_comments, has_leading_comments, has_middle_comments,
    has_prettier_ignore, has_trailing_comment, has_trailing_content_whitespace, is_inline_node,
    is_previous_line_empty,
};

pub(super) type Res<T> = Result<T, super::FormatError>;

/// Per-run state for Prettier's `language-yaml/printer-yaml.js` and `main/ast-to-doc.js`.
pub(super) struct PrintContext<'a> {
    pub(super) original_text: &'a str,
    pub(super) options: FormatOptions,
    pub(super) printed_empty_lines: HashSet<usize>,
    cache: HashMap<NodeId, Doc>,
    next_group_id: u32,
}

impl<'a> PrintContext<'a> {
    pub(super) fn new(_ast: &Ast, original_text: &'a str, options: FormatOptions) -> Self {
        Self {
            original_text,
            options,
            printed_empty_lines: HashSet::new(),
            cache: HashMap::new(),
            next_group_id: 0,
        }
    }

    pub(super) fn fresh_group_id(&mut self) -> GroupId {
        let id = GroupId(self.next_group_id);
        self.next_group_id = self.next_group_id.wrapping_add(1);
        id
    }

    pub(super) fn print_current(&mut self, path: &mut AstPath<'_>) -> Res<Doc> {
        let id = path.node_id();
        if let Some(cached) = self.cache.get(&id) {
            return Ok(cached.clone());
        }
        let doc = generic_print(self, path)?;
        self.cache.insert(id, doc.clone());
        Ok(doc)
    }

    pub(super) fn print_child(&mut self, path: &mut AstPath<'_>, id: NodeId) -> Res<Doc> {
        path.call(id, |path| self.print_current(path))
    }

    pub(super) fn print_field_opt(&mut self, path: &mut AstPath<'_>, field: Field) -> Res<Doc> {
        let Some(node) = path.node() else {
            return Ok(Doc::default());
        };
        let Some(id) = resolve_field(node, field) else {
            return Ok(Doc::default());
        };
        self.print_child(path, id)
    }

    pub(super) fn print_list(&mut self, path: &mut AstPath<'_>, field: Field) -> Res<Vec<Doc>> {
        path.call_list(field, |path, _, _| self.print_current(path))
    }
}

/// `genericPrint` from Prettier's `language-yaml/printer-yaml.js`.
#[allow(clippy::too_many_lines)] // Keep the upstream print steps in order.
fn generic_print(ctx: &mut PrintContext<'_>, path: &mut AstPath<'_>) -> Res<Doc> {
    let node = path.node().ok_or(super::FormatError::InvalidOffset)?;
    let mut parts = Vec::new();

    if !matches!(node.kind, NodeKind::MappingValue) && has_leading_comments(node) {
        let leading = ctx.print_list(path, Field::LeadingComments)?;
        parts.push(Doc::array(vec![join(&hardline(), leading), hardline()]));
    }

    let mut tag_and_anchor = Vec::new();
    if let Some(content) = &node.content {
        if let Some(tag) = content.tag {
            tag_and_anchor.push(tag);
        }
        if let Some(anchor) = content.anchor {
            tag_and_anchor.push(anchor);
        }
    }
    if tag_and_anchor.len() > 1 {
        tag_and_anchor.sort_by_key(|&id| path.get(id).map_or(0, |n| n.position.start.offset));
    }

    for (index, &id) in tag_and_anchor.iter().enumerate() {
        if index > 0 {
            parts.push(Doc::from(" "));
        }
        parts.push(ctx.print_child(path, id)?);
    }

    let next_empty_line = if matches!(
        node.kind,
        NodeKind::Mapping
            | NodeKind::Sequence
            | NodeKind::Comment(_)
            | NodeKind::Directive { .. }
            | NodeKind::MappingItem
            | NodeKind::SequenceItem
    ) && !path.is_last_descendant_node()
    {
        print_next_empty_line(ctx, path, ctx.original_text)
    } else {
        Doc::default()
    };

    if !tag_and_anchor.is_empty() {
        if matches!(node.kind, NodeKind::Sequence | NodeKind::Mapping) && !has_middle_comments(node)
        {
            parts.push(hardline());
        } else {
            parts.push(Doc::from(" "));
        }
    }

    if has_middle_comments(node) {
        let middle_count = node.content.as_ref().map_or(0, |c| c.middle_comments.len());
        let middle = ctx.print_list(path, Field::MiddleComments)?;
        parts.push(Doc::array(vec![
            if middle_count == 1 {
                Doc::default()
            } else {
                hardline()
            },
            join(&hardline(), middle),
            hardline(),
        ]));
    }

    if has_prettier_ignore(path) {
        let raw = ctx
            .original_text
            .get(node.position.start.byte..node.position.end.byte)
            .ok_or(super::FormatError::InvalidOffset)?
            .trim_end_matches(is_js_space);
        parts.push(replace_end_of_line(&Doc::from(raw), &literalline())?);
    } else {
        parts.push(super::doc::group(
            print_node(ctx, path)?,
            GroupOptions::default(),
        ));
    }

    if has_trailing_comment(node)
        && !matches!(
            node.kind,
            NodeKind::Document { .. } | NodeKind::DocumentHead
        )
        && let Some(trailing_id) = node.trailing_comment
    {
        let leading_space = if matches!(node.kind, NodeKind::MappingValue)
            && resolve_field(node, Field::Content).is_none()
        {
            ""
        } else {
            " "
        };
        let maybe_break = if path
            .parent()
            .is_some_and(|p| matches!(p.kind, NodeKind::MappingKey))
            && path
                .get_parent_node(2)
                .is_some_and(|gp| matches!(gp.kind, NodeKind::Mapping))
            && is_inline_node(Some(node))
        {
            Doc::default()
        } else {
            BREAK_PARENT
        };
        parts.push(line_suffix(Doc::array(vec![
            Doc::from(leading_space),
            maybe_break,
            ctx.print_child(path, trailing_id)?,
        ])));
    }

    if should_print_end_comments(node) {
        let indent = if matches!(node.kind, NodeKind::SequenceItem) {
            2
        } else {
            0
        };
        let first_line = if ends_with_block_with_trailing_whitespace(path.ast, node) {
            mark_as_root(literalline())
        } else {
            hardline()
        };
        let end_comment_docs = path.call_list(Field::EndComments, |path, id, _| {
            let comment = path.get(id).ok_or(super::FormatError::InvalidOffset)?;
            let extra_line =
                if is_previous_line_empty(ctx.original_text, comment.position.start.byte) {
                    hardline()
                } else {
                    Doc::default()
                };
            let printed = ctx.print_current(path)?;
            Ok(Doc::array(vec![extra_line, printed]))
        })?;
        parts.push(align_with_spaces(
            indent,
            Doc::array(vec![first_line, join(&hardline(), end_comment_docs)]),
        )?);
    }

    if matches!(node.kind, NodeKind::MappingItem | NodeKind::SequenceItem)
        && !path.is_last()
        && ends_with_block_with_trailing_whitespace(path.ast, node)
    {
        parts.push(mark_as_root(literalline()));
    }

    parts.push(next_empty_line);
    Ok(Doc::array(parts))
}

/// `printNode` from Prettier's `language-yaml/printer-yaml.js`.
#[allow(clippy::too_many_lines)] // Keep the upstream node switch in one place.
fn print_node(ctx: &mut PrintContext<'_>, path: &mut AstPath<'_>) -> Res<Doc> {
    let node = path.node().ok_or(super::FormatError::InvalidOffset)?;
    match &node.kind {
        NodeKind::Root { .. } => {
            let last_descendant_node = get_last_descendant_node(path.ast, node);
            let last_block_uses_keep_chomping = matches!(
                &last_descendant_node.kind,
                NodeKind::BlockLiteral(block) | NodeKind::BlockFolded(block)
                    if block.chomping == Chomping::Keep
            );
            let last_block_prints_trailing_line = last_block_uses_keep_chomping
                || matches!(
                    &last_descendant_node.kind,
                    NodeKind::BlockLiteral(block) | NodeKind::BlockFolded(block)
                        if has_trailing_content_whitespace(block)
                );
            let should_print_hardline = !last_block_prints_trailing_line;
            let mut last_document_end_marker_printed = false;
            let mut previous_document_prints_trailing_line = false;
            let mut parts = path.call_list(Field::Children, |path, doc_id, next_id| {
                let is_first = path.is_first();
                let is_last = path.is_last();
                let mut doc_parts = Vec::new();
                if !is_first && !previous_document_prints_trailing_line {
                    doc_parts.push(hardline());
                }
                doc_parts.push(ctx.print_current(path)?);
                let document = path.get(doc_id).ok_or(super::FormatError::InvalidOffset)?;
                let document_last_descendant = get_last_descendant_node(path.ast, document);
                let document_block_prints_trailing_line = matches!(
                    &document_last_descendant.kind,
                    NodeKind::BlockLiteral(block) | NodeKind::BlockFolded(block)
                        if has_trailing_content_whitespace(block)
                            || (is_last && block.chomping == Chomping::Keep)
                );
                if document_block_prints_trailing_line && !is_last {
                    doc_parts.push(literalline());
                }
                let next_doc = next_id.and_then(|id| path.get(id));
                let document_end_marker_printed =
                    should_print_document_end_marker(path.ast, document, is_last, next_doc);
                last_document_end_marker_printed = document_end_marker_printed;
                if document_end_marker_printed {
                    if !document_block_prints_trailing_line {
                        doc_parts.push(hardline());
                    }
                    doc_parts.push(Doc::from("..."));
                    if let Some(trailing_id) = document.trailing_comment {
                        doc_parts.push(Doc::from(" "));
                        doc_parts.push(ctx.print_child(path, trailing_id)?);
                    }
                }
                previous_document_prints_trailing_line =
                    document_block_prints_trailing_line && !document_end_marker_printed;
                Ok(Doc::array(doc_parts))
            })?;

            if should_print_hardline
                || (last_document_end_marker_printed && !last_block_uses_keep_chomping)
            {
                parts.push(hardline());
            }

            Ok(Doc::array(parts))
        }
        NodeKind::Document { .. } => {
            let mut parts = Vec::new();
            let head_id =
                resolve_field(node, Field::Head).ok_or(super::FormatError::InvalidOffset)?;
            let body_id =
                resolve_field(node, Field::Body).ok_or(super::FormatError::InvalidOffset)?;
            let head = path.get(head_id).ok_or(super::FormatError::InvalidOffset)?;
            let body = path.get(body_id).ok_or(super::FormatError::InvalidOffset)?;

            if should_print_document_head_end_marker(node, head) {
                if !head.children.is_empty() || !head.end_comments.is_empty() {
                    parts.push(ctx.print_child(path, head_id)?);
                }
                if let Some(trailing_id) = head.trailing_comment {
                    let trailing = path.call(head_id, |path| ctx.print_child(path, trailing_id))?;
                    parts.push(Doc::array(vec![Doc::from("---"), Doc::from(" "), trailing]));
                } else {
                    parts.push(Doc::from("---"));
                }
            }

            if should_print_document_body(body) {
                parts.push(ctx.print_child(path, body_id)?);
            }

            Ok(join(&hardline(), parts))
        }
        NodeKind::DocumentHead => {
            let mut items = ctx.print_list(path, Field::Children)?;
            items.extend(ctx.print_list(path, Field::EndComments)?);
            Ok(join(&hardline(), items))
        }
        NodeKind::DocumentBody => {
            let separator = if !node.children.is_empty() && !node.end_comments.is_empty() {
                let last_descendant_node = get_last_descendant_node(path.ast, node);
                match &last_descendant_node.kind {
                    NodeKind::BlockFolded(block) | NodeKind::BlockLiteral(block) => {
                        if block.chomping == Chomping::Keep {
                            Doc::default()
                        } else {
                            Doc::array(vec![hardline(), hardline()])
                        }
                    }
                    _ => {
                        let last_child = node
                            .children
                            .last()
                            .and_then(|&id| path.get(id))
                            .ok_or(super::FormatError::InvalidOffset)?;
                        let first_end_comment = path
                            .get(node.end_comments[0])
                            .ok_or(super::FormatError::InvalidOffset)?;
                        let should_preserve_empty_line =
                            matches!(last_child.kind, NodeKind::Mapping)
                                && is_previous_line_empty(
                                    ctx.original_text,
                                    first_end_comment.position.start.byte,
                                );
                        if should_preserve_empty_line {
                            mark_next_empty_line_printed(ctx, last_child);
                            Doc::array(vec![hardline(), hardline()])
                        } else {
                            hardline()
                        }
                    }
                }
            } else {
                Doc::default()
            };

            let children = ctx.print_list(path, Field::Children)?;
            let end_comments = ctx.print_list(path, Field::EndComments)?;
            Ok(Doc::array(vec![
                join(&hardline(), children),
                separator,
                join(&hardline(), end_comments),
            ]))
        }
        NodeKind::Directive { name, parameters } => {
            let mut parts = Vec::with_capacity(1 + parameters.len());
            parts.push(Doc::from(name.as_str()));
            for param in parameters {
                parts.push(Doc::from(param.as_str()));
            }
            Ok(Doc::array(vec![
                Doc::from("%"),
                join(&Doc::from(" "), parts),
            ]))
        }
        NodeKind::Comment(value) => Ok(Doc::array(vec![Doc::from("#"), Doc::from(value.as_str())])),
        NodeKind::Alias(value) => Ok(Doc::array(vec![Doc::from("*"), Doc::from(value.as_str())])),
        NodeKind::Tag(_) => {
            let text = ctx
                .original_text
                .get(node.position.start.byte..node.position.end.byte)
                .ok_or(super::FormatError::InvalidOffset)?;
            Ok(Doc::from(text))
        }
        NodeKind::Anchor(Some(value)) => {
            Ok(Doc::array(vec![Doc::from("&"), Doc::from(value.as_str())]))
        }
        NodeKind::Anchor(None) => Err(super::FormatError::MissingAnchorValue),
        NodeKind::Plain(_) => {
            let text = ctx
                .original_text
                .get(node.position.start.byte..node.position.end.byte)
                .ok_or(super::FormatError::InvalidOffset)?;
            Ok(print_flow_scalar_content(&node.kind, text, &ctx.options))
        }
        NodeKind::QuoteDouble(_) | NodeKind::QuoteSingle(_) => {
            let single_quote = "'";
            let double_quote = "\"";
            let start = node.position.start.byte + 1;
            let end = node
                .position
                .end
                .byte
                .checked_sub(1)
                .filter(|&end| end >= start)
                .ok_or(super::FormatError::InvalidOffset)?;
            let raw = ctx
                .original_text
                .get(start..end)
                .ok_or(super::FormatError::InvalidOffset)?;

            let is_single = matches!(node.kind, NodeKind::QuoteSingle(_));
            let is_double = matches!(node.kind, NodeKind::QuoteDouble(_));

            if ctx.options.preserve_quotes
                || (is_single && raw.contains('\\'))
                || (is_double && has_non_quote_escape(raw))
            {
                let original_quote = if is_double {
                    double_quote
                } else {
                    single_quote
                };
                return Ok(Doc::array(vec![
                    Doc::from(original_quote),
                    print_flow_scalar_content(&node.kind, raw, &ctx.options),
                    Doc::from(original_quote),
                ]));
            }

            if raw.contains(double_quote) {
                let transformed = if is_double {
                    raw.replace(r#"\""#, double_quote).replace('\'', "''")
                } else {
                    raw.to_owned()
                };
                return Ok(Doc::array(vec![
                    Doc::from(single_quote),
                    print_flow_scalar_content(&node.kind, &transformed, &ctx.options),
                    Doc::from(single_quote),
                ]));
            }

            if raw.contains(single_quote) {
                let transformed = if is_single {
                    raw.replace("''", single_quote)
                } else {
                    raw.to_owned()
                };
                return Ok(Doc::array(vec![
                    Doc::from(double_quote),
                    print_flow_scalar_content(&node.kind, &transformed, &ctx.options),
                    Doc::from(double_quote),
                ]));
            }

            let quote = if ctx.options.single_quote {
                single_quote
            } else {
                double_quote
            };
            Ok(Doc::array(vec![
                Doc::from(quote),
                print_flow_scalar_content(&node.kind, raw, &ctx.options),
                Doc::from(quote),
            ]))
        }
        NodeKind::BlockFolded(block) | NodeKind::BlockLiteral(block) => {
            print_block(ctx, path, block)
        }
        NodeKind::Mapping | NodeKind::Sequence => {
            let items = path.call_list(Field::Children, |path, child_id, _| {
                let is_last = path.is_last();
                let child = path
                    .get(child_id)
                    .ok_or(super::FormatError::InvalidOffset)?;
                let printed = ctx.print_current(path)?;
                let line_break =
                    if !is_last && !ends_with_block_with_trailing_whitespace(path.ast, child) {
                        hardline()
                    } else {
                        Doc::default()
                    };
                Ok(Doc::array(vec![printed, line_break]))
            })?;
            Ok(Doc::array(items))
        }
        NodeKind::SequenceItem => {
            let content = ctx.print_field_opt(path, Field::Content)?;
            Ok(Doc::array(vec![
                Doc::from("- "),
                align_with_spaces(2, content)?,
            ]))
        }
        NodeKind::MappingKey | NodeKind::MappingValue | NodeKind::FlowSequenceItem => {
            ctx.print_field_opt(path, Field::Content)
        }
        NodeKind::MappingItem | NodeKind::FlowMappingItem => print_mapping_item(ctx, path),
        NodeKind::FlowMapping | NodeKind::FlowSequence => print_flow_mapping(ctx, path),
    }
}

fn has_non_quote_escape(raw: &str) -> bool {
    raw.match_indices('\\')
        .any(|(idx, _)| raw[idx + 1..].chars().next().is_some_and(|c| c != '"'))
}

/// `shouldPrintDocumentBody` from Prettier's `language-yaml/printer-yaml.js`.
fn should_print_document_body(body: &Node) -> bool {
    !body.children.is_empty() || has_end_comments(body)
}

/// `shouldPrintDocumentEndMarker` from Prettier's `language-yaml/printer-yaml.js`.
fn should_print_document_end_marker(
    ast: &Ast,
    document: &Node,
    is_last: bool,
    next_document: Option<&Node>,
) -> bool {
    if matches!(
        document.kind,
        NodeKind::Document {
            document_end_marker: true,
            ..
        }
    ) {
        return true;
    }
    if has_trailing_comment(document) {
        return true;
    }
    if is_last {
        return false;
    }
    let Some(next_head) = next_document
        .and_then(|doc| resolve_field(doc, Field::Head))
        .and_then(|id| ast.get(id))
    else {
        return false;
    };
    !next_head.children.is_empty() || has_end_comments(next_head)
}

/// `shouldPrintDocumentHeadEndMarker` from Prettier's `language-yaml/printer-yaml.js`.
fn should_print_document_head_end_marker(document: &Node, head: &Node) -> bool {
    matches!(
        document.kind,
        NodeKind::Document {
            directives_end_marker: true,
            ..
        }
    ) || !head.children.is_empty()
        || has_end_comments(head)
        || has_trailing_comment(head)
}

/// `printFlowScalarContent` from Prettier's `language-yaml/printer-yaml.js`.
fn print_flow_scalar_content(node_kind: &NodeKind, content: &str, options: &FormatOptions) -> Doc {
    let line_contents = get_flow_scalar_line_contents(node_kind, content, options);
    let line_docs = line_contents.into_iter().map(|line_words| {
        let word_docs = line_words
            .into_iter()
            .map(|word| Doc::from(word.into_owned()));
        super::doc::fill(join_parts(&LINE, word_docs))
    });
    join(&hardline(), line_docs)
}
