use super::super::ast::{Node, NodeKind};
use super::super::doc::{Align, Doc, MAX_STRING_LENGTH, PrintError, SOFTLINE, align};
use super::super::path::AstPath;
use super::super::printer::PrintContext;
use super::super::utilities::{has_end_comments, is_next_line_empty};

/// `markNextEmptyLinePrinted` from Prettier's `language-yaml/print/misc.js`.
pub(in super::super) fn mark_next_empty_line_printed(ctx: &mut PrintContext<'_>, node: &Node) {
    ctx.printed_empty_lines.insert(node.position.end.offset);
}

fn has_next_empty_line_been_printed(ctx: &PrintContext<'_>, node: &Node) -> bool {
    ctx.printed_empty_lines.contains(&node.position.end.offset)
}

/// `printNextEmptyLine` from Prettier's `language-yaml/print/misc.js`.
pub(in super::super) fn print_next_empty_line(
    ctx: &mut PrintContext<'_>,
    path: &AstPath<'_>,
    original_text: &str,
) -> Doc {
    let Some(node) = path.node() else {
        return Doc::default();
    };
    if !has_next_empty_line_been_printed(ctx, node) {
        mark_next_empty_line_printed(ctx, node);
        if is_next_line_empty(node, original_text)
            && !path.parent().is_some_and(should_print_end_comments)
        {
            return SOFTLINE;
        }
    }
    Doc::default()
}

/// `shouldPrintEndComments` from Prettier's `language-yaml/print/misc.js`.
pub(in super::super) fn should_print_end_comments(node: &Node) -> bool {
    has_end_comments(node)
        && !matches!(
            node.kind,
            NodeKind::DocumentHead
                | NodeKind::DocumentBody
                | NodeKind::FlowMapping
                | NodeKind::FlowSequence
        )
}

/// `alignWithSpaces` from Prettier's `language-yaml/print/misc.js`.
pub(in super::super) fn align_with_spaces(width: usize, doc: Doc) -> Result<Doc, PrintError> {
    if width > MAX_STRING_LENGTH {
        return Err(PrintError::OutputTooLarge);
    }
    let mut spaces = String::new();
    spaces
        .try_reserve(width)
        .map_err(|_| PrintError::OutputTooLarge)?;
    spaces.extend(std::iter::repeat_n(' ', width));
    Ok(align(Align::Text(spaces), doc))
}
