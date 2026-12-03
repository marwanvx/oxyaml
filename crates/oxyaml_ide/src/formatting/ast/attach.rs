use super::utils::{define_parents, get_last, get_point_text};
use super::{Ast, Node, NodeId, NodeKind, Position, YamlSyntaxError};

/// One line of the node table in yaml-unist-parser's `attach.ts`.
#[derive(Clone, Default)]
struct LineNodes {
    leading_attachable_node: Option<NodeId>,
    trailing_attachable_node: Option<NodeId>,
    trailing_node: Option<NodeId>,
    comment: Option<NodeId>,
}

/// yaml-unist-parser's `attach.ts`.
pub(super) fn attach_comments(ast: &mut Ast, text: &str) -> Result<(), YamlSyntaxError> {
    define_parents(ast, ast.root, None);
    let node_table = create_node_table(ast);

    let root = &ast.nodes[ast.root.0];
    let NodeKind::Root { comments } = &root.kind else {
        return Ok(());
    };
    let mut documents = root.children.clone().into_iter().peekable();
    let Some(mut document) = documents.next() else {
        return Ok(());
    };
    for comment in comments.clone() {
        let node = &ast.nodes[comment.0];
        if node.parent.is_some() {
            continue;
        }
        let line = node.position.start.line;
        while let Some(next) = documents.next_if(|_| line > ast.nodes[document.0].position.end.line)
        {
            document = next;
        }
        let parent = attach_comment(ast, comment, &node_table, document, text)?;
        ast.nodes[comment.0].parent = Some(parent);
    }
    Ok(())
}

/// yaml-unist-parser's `createNodeTable` in `attach.ts`.
fn create_node_table(ast: &Ast) -> Vec<LineNodes> {
    let root = &ast.nodes[ast.root.0];
    // Keep a sentinel at index 0 so source lines can index the table directly.
    let mut node_table = vec![LineNodes::default(); root.position.end.line + 1];
    if let NodeKind::Root { comments } = &root.kind {
        for &comment in comments {
            node_table[ast.nodes[comment.0].position.start.line].comment = Some(comment);
        }
    }
    init_node_table(&mut node_table, ast);
    node_table
}

/// yaml-unist-parser's `initNodeTable` in `attach.ts`.
fn init_node_table(node_table: &mut [LineNodes], ast: &Ast) {
    let mut pending = vec![ast.root];
    while let Some(id) = pending.pop() {
        let node = &ast.nodes[id.0];
        let Position { start, end } = node.position;
        if start.offset == end.offset {
            continue;
        }

        if node.kind.has_leading_comments() {
            let leading = &mut node_table[start.line].leading_attachable_node;
            if leading.is_none_or(|id| start.column < ast.nodes[id.0].position.start.column) {
                *leading = Some(id);
            }
        }

        if node.kind.has_trailing_comment()
            && end.column > 1
            && !matches!(
                node.kind,
                NodeKind::Document { .. } | NodeKind::DocumentHead
            )
        {
            let trailing = &mut node_table[end.line].trailing_attachable_node;
            if trailing.is_none_or(|id| end.column >= ast.nodes[id.0].position.end.column) {
                *trailing = Some(id);
            }
        }

        if !matches!(
            node.kind,
            NodeKind::Root { .. }
                | NodeKind::Document { .. }
                | NodeKind::DocumentHead
                | NodeKind::DocumentBody
        ) {
            for line in
                std::iter::once(end.line).chain((start.line != end.line).then_some(start.line))
            {
                let trailing = &mut node_table[line].trailing_node;
                if trailing.is_none_or(|id| end.column >= ast.nodes[id.0].position.end.column) {
                    *trailing = Some(id);
                }
            }
        }

        pending.extend(node.children.iter().copied().rev());
    }
}

/// yaml-unist-parser's `attachComment` in `attach.ts`, returning the comment's owner.
fn attach_comment(
    ast: &mut Ast,
    comment: NodeId,
    node_table: &[LineNodes],
    document: NodeId,
    text: &str,
) -> Result<NodeId, YamlSyntaxError> {
    let position = ast.nodes[comment.0].position;
    let comment_line = position.start.line;
    if let Some(owner) = node_table[comment_line].trailing_attachable_node {
        let trailing = &mut ast.nodes[owner.0].trailing_comment;
        if trailing.is_some() {
            return Err(YamlSyntaxError {
                code: None,
                source_text: text.to_owned(),
                position: Position {
                    start: position.start,
                    end: position.start,
                },
                message: format!(
                    "Unexpected multiple trailing comment at {}",
                    get_point_text(position.start)
                ),
            });
        }
        *trailing = Some(comment);
        return Ok(owner);
    }

    let document_position = ast.nodes[document.0].position;
    for line in (document_position.start.line..=comment_line).rev() {
        let row = &node_table[line];
        let mut current = if let Some(trailing) = row.trailing_node {
            trailing
        } else if line != comment_line
            && let Some(parent) = row.comment.and_then(|id| ast.nodes[id.0].parent)
        {
            parent
        } else {
            continue;
        };

        let node = &ast.nodes[current.0];
        if matches!(node.kind, NodeKind::Sequence | NodeKind::Mapping)
            && let Some(&first) = node.children.first()
        {
            current = first;
        }

        let node = &ast.nodes[current.0];
        if matches!(node.kind, NodeKind::MappingItem)
            && let [key, value] = node.children.as_slice()
        {
            current = if is_explicit_mapping_key(ast, &ast.nodes[key.0]) {
                *key
            } else {
                *value
            };
        }

        loop {
            let node = &ast.nodes[current.0];
            if should_own_end_comment(ast, node, position) {
                ast.nodes[current.0].end_comments.push(comment);
                return Ok(current);
            }
            let Some(parent) = node.parent else {
                break;
            };
            current = parent;
        }
        break;
    }

    for row in node_table
        .iter()
        .take(document_position.end.line + 1)
        .skip(comment_line + 1)
    {
        if let Some(owner) = row.leading_attachable_node {
            ast.nodes[owner.0].leading_comments.push(comment);
            return Ok(owner);
        }
    }

    let body = ast.nodes[document.0].children[1];
    ast.nodes[body.0].end_comments.push(comment);
    Ok(body)
}

/// yaml-unist-parser's `shouldOwnEndComment` in `attach.ts`.
fn should_own_end_comment(ast: &Ast, node: &Node, comment: Position) -> bool {
    if node.position.start.offset < comment.start.offset
        && node.position.end.offset > comment.end.offset
        && matches!(node.kind, NodeKind::FlowMapping | NodeKind::FlowSequence)
    {
        return get_last(&node.children)
            .is_none_or(|id| comment.start.line > ast.nodes[id.0].position.end.line);
    }

    if comment.end.offset < node.position.end.offset {
        return false;
    }

    match node.kind {
        NodeKind::SequenceItem => comment.start.column > node.position.start.column,
        NodeKind::MappingKey | NodeKind::MappingValue => {
            node.parent
                .is_some_and(|id| comment.start.column > ast.nodes[id.0].position.start.column)
                && match node.children.as_slice() {
                    [] => true,
                    [id] => !matches!(
                        ast.nodes[id.0].kind,
                        NodeKind::BlockFolded(_) | NodeKind::BlockLiteral(_)
                    ),
                    _ => false,
                }
                && (matches!(node.kind, NodeKind::MappingValue)
                    || is_explicit_mapping_key(ast, node))
        }
        _ => false,
    }
}

/// yaml-unist-parser's `isExplicitMappingKey` in `attach.ts`.
fn is_explicit_mapping_key(ast: &Ast, node: &Node) -> bool {
    // Mapping keys are built by transformRange, which always creates two distinct Point objects.
    node.children
        .first()
        .is_none_or(|id| node.position.start.offset != ast.nodes[id.0].position.start.offset)
}
