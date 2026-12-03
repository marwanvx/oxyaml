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
    wide: Vec<(usize, usize)>,
}

impl<'a> Context<'a> {
    pub fn new(text: &'a str, lines: LineIndex) -> Self {
        let mut excess = 0;
        let wide = text
            .char_indices()
            .filter(|(_, c)| !c.is_ascii())
            .map(|(byte, c)| {
                excess += c.len_utf8() - c.len_utf16();
                (byte + c.len_utf8(), excess)
            })
            .collect();
        Self {
            text,
            comments: Vec::new(),
            nodes: Vec::new(),
            lines,
            wide,
        }
    }

    pub fn utf16_offset(&self, byte: usize) -> usize {
        let past = self.wide.partition_point(|&(end, _)| end <= byte);
        byte - past.checked_sub(1).map_or(0, |i| self.wide[i].1)
    }

    pub fn transform_offset(&self, byte: usize) -> Point {
        let (line, start) = self.lines.raw_line_start(byte);
        let offset = self.utf16_offset(byte);
        Point {
            line: line + 1,
            column: offset - self.utf16_offset(start) + 1,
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
