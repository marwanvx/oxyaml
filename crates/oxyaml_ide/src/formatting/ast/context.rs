use oxyaml_syntax::{LineIndex, cst::Tok};

use super::factories::create_position;
use super::transforms::transform_comment;
use super::{Ast, Node, NodeId, Point, Position};

/// yaml-unist-parser's `transforms/context.ts`.
pub(super) struct Context<'a> {
    pub text: &'a str,
    pub comments: Vec<NodeId>,
    pub nodes: Vec<Node>,
    lines: LineIndex,
}

impl<'a> Context<'a> {
    pub fn new(text: &'a str, lines: LineIndex) -> Self {
        Self {
            text,
            comments: Vec::new(),
            nodes: Vec::new(),
            lines,
        }
    }

    pub fn transform_offset(&self, byte: usize) -> Point {
        let (line, start) = self.lines.raw_line_start(byte);
        let offset = self.lines.utf16_offset(byte);
        Point {
            line: line + 1,
            column: offset - self.lines.utf16_offset(start) + 1,
            offset,
            byte,
        }
    }

    pub fn transform_range(&self, start: usize, end: usize) -> Position {
        create_position(self.transform_offset(start), self.transform_offset(end))
    }

    pub fn transform_comment(&mut self, token: &Tok<'_>) -> NodeId {
        let comment = transform_comment(token, self);
        self.comments.push(comment);
        comment
    }

    pub fn add(&mut self, node: Node) -> NodeId {
        let id = NodeId(self.nodes.len());
        self.nodes.push(node);
        id
    }

    pub fn position(&self, id: NodeId) -> Position {
        self.nodes[id.0].position
    }

    pub fn finish(self, root: NodeId) -> Ast {
        Ast {
            root,
            nodes: self.nodes,
        }
    }
}
