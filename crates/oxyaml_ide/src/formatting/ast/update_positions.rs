use super::utils::{create_updater, get_last};
use super::{Ast, NodeId, NodeKind, Point};

/// yaml-unist-parser's `utils/update-positions.ts`, using a postorder stack.
pub(super) fn update_positions(ast: &mut Ast) {
    let mut pending = vec![(ast.root, false)];
    while let Some((id, children_updated)) = pending.pop() {
        let node = &ast.nodes[id.0];
        if !node.kind.is_parent() {
            continue;
        }
        if children_updated {
            update_position(ast, id);
        } else {
            pending.push((id, true));
            pending.extend(node.children.iter().rev().map(|&child| (child, false)));
        }
    }
}

/// The per-node updates in yaml-unist-parser's `utils/update-positions.ts`.
fn update_position(ast: &mut Ast, id: NodeId) {
    let node = &ast.nodes[id.0];
    if matches!(node.kind, NodeKind::Document { .. })
        && let [head, body] = *node.children.as_slice()
    {
        let head_position = ast.nodes[head.0].position;
        let body_position = ast.nodes[body.0].position;
        if head_position.start.offset == head_position.end.offset {
            let position = &mut ast.nodes[head.0].position;
            position.start = body_position.start;
            position.end = body_position.start;
        } else if body_position.start.offset == body_position.end.offset {
            let position = &mut ast.nodes[body.0].position;
            position.start = head_position.end;
            position.end = head_position.end;
        }
    }

    let node = &ast.nodes[id.0];
    let mut position = node.position;
    {
        let mut update_start_point = create_updater(
            &mut position.start,
            |point| *point,
            |point, value| *point = value,
            should_update_start_point,
        );
        let mut update_end_point = create_updater(
            &mut position.end,
            |point| *point,
            |point, value| *point = value,
            should_update_end_point,
        );

        if let (Some(first), Some(last)) = (node.end_comments.first(), get_last(&node.end_comments))
        {
            update_start_point(ast.nodes[first.0].position.start);
            update_end_point(ast.nodes[last.0].position.end);
        }

        if let (Some(first), Some(last)) = (node.children.first(), get_last(&node.children)) {
            let first = &ast.nodes[first.0];
            let last = &ast.nodes[last.0];
            update_start_point(first.position.start);
            update_end_point(last.position.end);

            if let Some(comment) = first.leading_comments.first() {
                update_start_point(ast.nodes[comment.0].position.start);
            }
            if let Some(content) = &first.content {
                if let Some(tag) = content.tag {
                    update_start_point(ast.nodes[tag.0].position.start);
                }
                if let Some(anchor) = content.anchor {
                    update_start_point(ast.nodes[anchor.0].position.start);
                }
            }
            if let Some(comment) = last.trailing_comment {
                update_end_point(ast.nodes[comment.0].position.end);
            }
        }
    }
    ast.nodes[id.0].position = position;
}

/// yaml-unist-parser's `shouldUpdateStartPoint` in `utils/update-positions.ts`.
fn should_update_start_point(reduced: Point, value: Point) -> bool {
    value.offset < reduced.offset
}

/// yaml-unist-parser's `shouldUpdateEndPoint` in `utils/update-positions.ts`.
fn should_update_end_point(reduced: Point, value: Point) -> bool {
    value.offset > reduced.offset
}
