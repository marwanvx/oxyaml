use super::super::ast::{BlockValue, Chomping, NodeKind};
use super::super::doc::{
    Doc, LINE, TRIM, dedent, dedent_to_root, fill, hardline, join_parts, literalline, mark_as_root,
};
use super::super::path::{AstPath, Field, resolve_field};
use super::super::printer::{PrintContext, Res};
use super::super::utilities::{
    get_block_value_line_contents, has_indicator_comment, has_trailing_content_whitespace,
};
use super::misc::align_with_spaces;

/// `printBlock` from Prettier's `language-yaml/print/block.js`.
pub(in super::super) fn print_block(
    ctx: &mut PrintContext<'_>,
    path: &mut AstPath<'_>,
    block: &BlockValue,
) -> Res<Doc> {
    let node = path
        .node()
        .ok_or(super::super::FormatError::InvalidOffset)?;
    let parent_indent = path
        .ancestors()
        .filter(|ancestor| matches!(ancestor.kind, NodeKind::Sequence | NodeKind::Mapping))
        .count();
    let is_last_descendant = path.is_last_descendant_node();

    let mut parts = vec![Doc::from(
        if matches!(node.kind, NodeKind::BlockFolded(_)) {
            ">"
        } else {
            "|"
        },
    )];
    if let Some(indent) = block.indent {
        parts.push(Doc::from(indent.to_string()));
    }
    match block.chomping {
        Chomping::Clip => {}
        Chomping::Keep => parts.push(Doc::from("+")),
        Chomping::Strip => parts.push(Doc::from("-")),
    }
    if has_indicator_comment(node)
        && let Some(comment_id) = resolve_field(node, Field::IndicatorComment)
    {
        parts.push(Doc::from(" "));
        parts.push(ctx.print_child(path, comment_id)?);
    }

    let line_contents = get_block_value_line_contents(
        node,
        block,
        parent_indent,
        is_last_descendant,
        ctx.original_text,
        &ctx.options,
    );
    let mut contents_parts = Vec::new();
    let last_line_index = line_contents.len().saturating_sub(1);
    for (index, line_words) in line_contents.into_iter().enumerate() {
        if index == 0 {
            contents_parts.push(hardline());
        }
        let line_empty = line_words.is_empty();
        let word_docs = line_words
            .into_iter()
            .map(|word| Doc::from(word.into_owned()));
        contents_parts.push(fill(join_parts(&LINE, word_docs)));
        if index != last_line_index {
            contents_parts.push(if line_empty {
                hardline()
            } else {
                mark_as_root(literalline())
            });
        } else if is_last_descendant
            && (block.chomping == Chomping::Keep || has_trailing_content_whitespace(block))
        {
            contents_parts.push(dedent_to_root(if line_empty {
                hardline()
            } else {
                literalline()
            }));
        } else if line_empty && has_trailing_content_whitespace(block) {
            contents_parts.push(TRIM);
        }
    }

    let inner = Doc::array(contents_parts);
    if let Some(indent) = block.indent {
        let width = usize::from(indent).saturating_sub(1) + parent_indent;
        parts.push(dedent_to_root(align_with_spaces(width, inner)?));
    } else {
        parts.push(dedent(align_with_spaces(ctx.options.tab_width, inner)?));
    }

    Ok(Doc::array(parts))
}
