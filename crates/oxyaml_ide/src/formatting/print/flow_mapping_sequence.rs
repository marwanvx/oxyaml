use super::super::ast::NodeKind;
use super::super::doc::{Doc, LINE, SOFTLINE, hardline, if_break, join};
use super::super::options::TrailingComma;
use super::super::path::{AstPath, Field, resolve_field};
use super::super::printer::{PrintContext, Res};
use super::super::utilities::{has_end_comments, is_empty_node};
use super::misc::{align_with_spaces, print_next_empty_line};

/// `printFlowMapping` and `printFlowSequence` from Prettier's `language-yaml/print/flow-mapping-sequence.js`.
pub(in super::super) fn print_flow_mapping(
    ctx: &mut PrintContext<'_>,
    path: &mut AstPath<'_>,
) -> Res<Doc> {
    let node = path
        .node()
        .ok_or(super::super::FormatError::InvalidOffset)?;
    let is_mapping = matches!(node.kind, NodeKind::FlowMapping);
    let open_marker = if is_mapping { "{" } else { "[" };
    let close_marker = if is_mapping { "}" } else { "]" };

    let mut bracket_spacing = SOFTLINE;
    if is_mapping && !node.children.is_empty() && ctx.options.bracket_spacing {
        bracket_spacing = LINE;
    }

    let is_last_item_empty_mapping_item = node
        .children
        .last()
        .and_then(|&id| path.get(id))
        .is_some_and(|last_item| {
            matches!(last_item.kind, NodeKind::FlowMappingItem)
                && resolve_field(last_item, Field::Key)
                    .and_then(|id| path.get(id))
                    .is_some_and(is_empty_node)
                && resolve_field(last_item, Field::Value)
                    .and_then(|id| path.get(id))
                    .is_some_and(is_empty_node)
        });

    let trailing_comma = if ctx.options.trailing_comma == TrailingComma::None {
        Doc::default()
    } else {
        if_break(Doc::from(","), Doc::default(), None)
    };

    let end_comments_doc = if has_end_comments(node) {
        let comments = ctx.print_list(path, Field::EndComments)?;
        Doc::array(vec![hardline(), join(&hardline(), comments)])
    } else {
        Doc::default()
    };

    let children_doc = print_children(ctx, path)?;
    let inner = align_with_spaces(
        ctx.options.tab_width,
        Doc::array(vec![
            bracket_spacing.clone(),
            children_doc,
            trailing_comma,
            end_comments_doc,
        ]),
    )?;

    Ok(Doc::array(vec![
        Doc::from(open_marker),
        inner,
        if is_last_item_empty_mapping_item {
            Doc::default()
        } else {
            bracket_spacing
        },
        Doc::from(close_marker),
    ]))
}

/// `printChildren` from Prettier's `language-yaml/print/flow-mapping-sequence.js`.
fn print_children(ctx: &mut PrintContext<'_>, path: &mut AstPath<'_>) -> Res<Doc> {
    let items = path.call_list(Field::Children, |path, id, next_id| {
        let is_last = path.is_last();
        let node = path.get(id);
        let next = next_id.and_then(|nid| path.get(nid));
        let printed = ctx.print_current(path)?;
        let tail = if is_last {
            Doc::default()
        } else {
            let empty_line = match (node, next) {
                (Some(node), Some(next))
                    if node.position.start.line != next.position.start.line =>
                {
                    print_next_empty_line(ctx, path, ctx.original_text)
                }
                _ => Doc::default(),
            };
            Doc::array(vec![Doc::from(","), LINE, empty_line])
        };
        Ok(Doc::array(vec![printed, tail]))
    })?;
    Ok(Doc::array(items))
}
