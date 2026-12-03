use super::super::FormatOptions;
use super::super::ast::{Node, NodeKind};
use super::super::doc::{Doc, GroupOptions, LINE, conditional_group, group, hardline, if_break};
use super::super::options::ProseWrap;
use super::super::path::{AstPath, Field, resolve_field};
use super::super::printer::{PrintContext, Res};
use super::super::utilities::{
    has_end_comments, has_leading_comments, has_middle_comments, has_trailing_comment,
    is_empty_node, is_inline_node, js_string_contains_ascii,
};
use super::misc::align_with_spaces;

/// `printMappingItem` from Prettier's `language-yaml/print/mapping-item.js`.
#[allow(clippy::too_many_lines)] // Keep the upstream mapping item layout branches together.
pub(in super::super) fn print_mapping_item(
    ctx: &mut PrintContext<'_>,
    path: &mut AstPath<'_>,
) -> Res<Doc> {
    let node = path
        .node()
        .ok_or(super::super::FormatError::InvalidOffset)?;
    let parent = path
        .parent()
        .ok_or(super::super::FormatError::InvalidOffset)?;
    let key_id = resolve_field(node, Field::Key).ok_or(super::super::FormatError::InvalidOffset)?;
    let value_id =
        resolve_field(node, Field::Value).ok_or(super::super::FormatError::InvalidOffset)?;
    let key = path
        .get(key_id)
        .ok_or(super::super::FormatError::InvalidOffset)?;
    let value = path
        .get(value_id)
        .ok_or(super::super::FormatError::InvalidOffset)?;

    let is_empty_mapping_key = is_empty_node(key);
    let is_empty_mapping_value = is_empty_node(value);

    if is_empty_mapping_key && is_empty_mapping_value {
        return Ok(Doc::from(": "));
    }

    let printed_key = ctx.print_child(path, key_id)?;
    let key_content = resolve_field(key, Field::Content).and_then(|id| path.get(id));
    let space_before_colon = if needs_space_in_front_of_mapping_value(key_content) {
        Doc::from(" ")
    } else {
        Doc::default()
    };

    if is_empty_mapping_value {
        if matches!(node.kind, NodeKind::FlowMappingItem)
            && matches!(parent.kind, NodeKind::FlowMapping)
        {
            return Ok(printed_key);
        }

        let parent_is_set = parent
            .content
            .as_ref()
            .and_then(|c| c.tag)
            .and_then(|id| path.get(id))
            .is_some_and(
                |tag| matches!(&tag.kind, NodeKind::Tag(v) if v == "tag:yaml.org,2002:set"),
            );

        if matches!(node.kind, NodeKind::MappingItem)
            && is_absolutely_printed_as_single_line_node(
                key_content,
                ctx.original_text,
                &ctx.options,
            )
            && !key_content.is_some_and(has_trailing_comment)
            && !parent_is_set
        {
            return Ok(Doc::array(vec![
                printed_key,
                space_before_colon,
                Doc::from(":"),
            ]));
        }

        return Ok(Doc::array(vec![
            Doc::from("? "),
            align_with_spaces(2, printed_key)?,
        ]));
    }

    let printed_value = ctx.print_child(path, value_id)?;
    if is_empty_mapping_key {
        return Ok(Doc::array(vec![
            Doc::from(": "),
            align_with_spaces(2, printed_value)?,
        ]));
    }

    let value_content = resolve_field(value, Field::Content).and_then(|id| path.get(id));

    // force explicit Key
    if has_leading_comments(value) || !is_inline_node(key_content) {
        let mut parts = vec![
            Doc::from("? "),
            align_with_spaces(2, printed_key)?,
            hardline(),
        ];
        let leading_comments = path.call(value_id, |path| {
            ctx.print_list(path, Field::LeadingComments)
        })?;
        for comment in leading_comments {
            parts.push(Doc::array(vec![comment, hardline()]));
        }
        parts.push(Doc::from(": "));
        parts.push(align_with_spaces(2, printed_value)?);
        return Ok(Doc::array(parts));
    }

    // force singleline
    if is_single_line_node(key_content)
        && !key_content.is_some_and(has_leading_comments)
        && !key_content.is_some_and(has_middle_comments)
        && !key_content.is_some_and(has_trailing_comment)
        && !has_end_comments(key)
        && !value_content.is_some_and(has_leading_comments)
        && !value_content.is_some_and(has_middle_comments)
        && !has_end_comments(value)
        && is_absolutely_printed_as_single_line_node(value_content, ctx.original_text, &ctx.options)
        && is_absolutely_printed_as_single_line_node(key_content, ctx.original_text, &ctx.options)
    {
        return Ok(Doc::array(vec![
            printed_key,
            space_before_colon,
            Doc::from(": "),
            printed_value,
        ]));
    }

    let group_id = ctx.fresh_group_id();
    let grouped_key = group(
        Doc::array(vec![
            if_break(Doc::from("? "), Doc::default(), None),
            group(
                align_with_spaces(2, printed_key.clone())?,
                GroupOptions {
                    id: Some(group_id),
                    ..GroupOptions::default()
                },
            ),
        ]),
        GroupOptions::default(),
    );

    // Construct both explicit and implicit mapping values.
    let explicit_mapping_value = Doc::array(vec![
        hardline(),
        Doc::from(": "),
        align_with_spaces(2, printed_value.clone())?,
    ]);

    let mut implicit_mapping_value_parts = vec![space_before_colon, Doc::from(":")];
    if has_end_comments(value)
        && let Some(vc) = value_content
        && matches!(vc.kind, NodeKind::FlowMapping | NodeKind::FlowSequence)
        && vc.children.is_empty()
    {
        implicit_mapping_value_parts.push(Doc::from(" "));
    } else if value_content.is_some_and(has_leading_comments)
        || (has_end_comments(value)
            && value_content
                .is_some_and(|vc| !matches!(vc.kind, NodeKind::Mapping | NodeKind::Sequence)))
        || (matches!(parent.kind, NodeKind::Mapping)
            && key_content.is_some_and(has_trailing_comment)
            && is_inline_node(value_content))
        || value_content.is_some_and(|vc| {
            matches!(vc.kind, NodeKind::Mapping | NodeKind::Sequence)
                && vc
                    .content
                    .as_ref()
                    .is_none_or(|c| c.tag.is_none() && c.anchor.is_none())
        })
    {
        implicit_mapping_value_parts.push(hardline());
    } else if value_content.is_some() {
        implicit_mapping_value_parts.push(LINE);
    } else if has_trailing_comment(value) {
        implicit_mapping_value_parts.push(Doc::from(" "));
    }
    implicit_mapping_value_parts.push(printed_value);
    let implicit_mapping_value = align_with_spaces(
        ctx.options.tab_width,
        Doc::array(implicit_mapping_value_parts),
    )?;

    if is_absolutely_printed_as_single_line_node(key_content, ctx.original_text, &ctx.options)
        && !key_content.is_some_and(has_leading_comments)
        && !key_content.is_some_and(has_middle_comments)
        && !key_content.is_some_and(has_trailing_comment)
        && !has_end_comments(key)
    {
        return Ok(conditional_group(
            vec![Doc::array(vec![printed_key, implicit_mapping_value])],
            GroupOptions::default(),
        )?);
    }

    Ok(conditional_group(
        vec![Doc::array(vec![
            grouped_key,
            if_break(
                explicit_mapping_value,
                implicit_mapping_value,
                Some(group_id),
            ),
        ])],
        GroupOptions::default(),
    )?)
}

/// `isAbsolutelyPrintedAsSingleLineNode` from Prettier's `language-yaml/print/mapping-item.js`.
fn is_absolutely_printed_as_single_line_node(
    node: Option<&Node>,
    original_text: &str,
    options: &FormatOptions,
) -> bool {
    let Some(node) = node else {
        return true;
    };
    let value = match &node.kind {
        NodeKind::Plain(value) | NodeKind::QuoteSingle(value) | NodeKind::QuoteDouble(value) => {
            value
        }
        NodeKind::Alias(_) => return true,
        _ => return false,
    };

    if options.prose_wrap == ProseWrap::Preserve {
        return node.position.start.line == node.position.end.line;
    }

    if original_text
        .get(node.position.start.byte..node.position.end.byte)
        .is_some_and(|slice| slice.split('\n').any(|line| line.ends_with('\\')))
    {
        return false;
    }

    match options.prose_wrap {
        ProseWrap::Never => !js_string_contains_ascii(value, b'\n'),
        ProseWrap::Always => {
            !js_string_contains_ascii(value, b'\n') && !js_string_contains_ascii(value, b' ')
        }
        ProseWrap::Preserve => false,
    }
}

/// `needsSpaceInFrontOfMappingValue` from Prettier's `language-yaml/print/mapping-item.js`.
fn needs_space_in_front_of_mapping_value(key_content: Option<&Node>) -> bool {
    key_content.is_some_and(|node| matches!(node.kind, NodeKind::Alias(_)))
}

/// `isSingleLineNode` from Prettier's `language-yaml/print/mapping-item.js`.
fn is_single_line_node(node: Option<&Node>) -> bool {
    let Some(node) = node else {
        return true;
    };
    match node.kind {
        NodeKind::Plain(_) | NodeKind::QuoteDouble(_) | NodeKind::QuoteSingle(_) => {
            node.position.start.line == node.position.end.line
        }
        NodeKind::Alias(_) => true,
        _ => false,
    }
}
