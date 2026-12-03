use super::ast::{Ast, Node, NodeId, NodeKind};

/// Property or element step in Prettier's `common/ast-path.js`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
    Children,
    Head,
    Body,
    Content,
    Key,
    Value,
    LeadingComments,
    MiddleComments,
    IndicatorComment,
    EndComments,
}

#[derive(Clone, Copy)]
enum Entry {
    Node {
        node: NodeId,
    },
    Element {
        index: usize,
        len: usize,
        node: NodeId,
    },
}

impl Entry {
    fn node_id(self) -> NodeId {
        match self {
            Self::Node { node } | Self::Element { node, .. } => node,
        }
    }
}

/// `AstPath` from Prettier's `common/ast-path.js` over the arena `Ast`.
pub(super) struct AstPath<'a> {
    pub(super) ast: &'a Ast,
    stack: Vec<Entry>,
}

impl<'a> AstPath<'a> {
    pub(super) fn new(ast: &'a Ast) -> Self {
        Self {
            ast,
            stack: vec![Entry::Node { node: ast.root }],
        }
    }

    pub(super) fn node_id(&self) -> NodeId {
        self.stack
            .last()
            .map_or(self.ast.root, |entry| entry.node_id())
    }

    pub(super) fn node(&self) -> Option<&'a Node> {
        self.ast.get(self.node_id())
    }

    pub(super) fn get(&self, id: NodeId) -> Option<&'a Node> {
        self.ast.get(id)
    }

    pub(super) fn parent_id(&self) -> Option<NodeId> {
        self.get_node_id(1)
    }

    pub(super) fn parent(&self) -> Option<&'a Node> {
        self.parent_id().and_then(|id| self.ast.get(id))
    }

    pub(super) fn get_parent_node(&self, count: usize) -> Option<&'a Node> {
        self.get_node_id(count + 1).and_then(|id| self.ast.get(id))
    }

    fn get_node_id(&self, count: usize) -> Option<NodeId> {
        let index = self.stack.len().checked_sub(1 + count)?;
        Some(self.stack[index].node_id())
    }

    pub(super) fn ancestors(&self) -> impl Iterator<Item = &'a Node> + '_ {
        self.stack[..self.stack.len().saturating_sub(1)]
            .iter()
            .rev()
            .filter_map(|entry| self.ast.get(entry.node_id()))
    }

    pub(super) fn is_first(&self) -> bool {
        matches!(self.stack.last(), Some(Entry::Element { index: 0, .. }))
    }

    pub(super) fn is_last(&self) -> bool {
        matches!(
            self.stack.last(),
            Some(Entry::Element { index, len, .. }) if *index + 1 == *len
        )
    }

    pub(super) fn is_last_descendant_node(&self) -> bool {
        let Some(node) = self.node() else {
            return false;
        };
        if matches!(
            node.kind,
            NodeKind::Tag(_) | NodeKind::Anchor(_) | NodeKind::Comment(_)
        ) {
            return false;
        }
        for entry in &self.stack {
            if let Entry::Element { index, len, .. } = entry
                && *index + 1 != *len
            {
                return false;
            }
        }
        true
    }

    pub(super) fn call<R>(&mut self, id: NodeId, f: impl FnOnce(&mut Self) -> R) -> R {
        self.stack.push(Entry::Node { node: id });
        let result = f(self);
        self.stack.pop();
        result
    }

    pub(super) fn call_list<R>(
        &mut self,
        field: Field,
        mut f: impl FnMut(&mut Self, NodeId, Option<NodeId>) -> Result<R, super::FormatError>,
    ) -> Result<Vec<R>, super::FormatError> {
        let ids = list_field(self.node().ok_or(super::FormatError::InvalidOffset)?, field);
        let len = ids.len();
        let mut results = Vec::with_capacity(len);
        for index in 0..len {
            let id = ids[index];
            let next = ids.get(index + 1).copied();
            self.stack.push(Entry::Element {
                index,
                len,
                node: id,
            });
            let result = f(self, id, next);
            self.stack.pop();
            results.push(result?);
        }
        Ok(results)
    }
}

pub(super) fn resolve_field(node: &Node, field: Field) -> Option<NodeId> {
    match field {
        Field::Head | Field::Content | Field::Key => node.children.first().copied(),
        Field::Body | Field::Value => node.children.get(1).copied(),
        Field::IndicatorComment => node.indicator_comment,
        Field::Children | Field::LeadingComments | Field::MiddleComments | Field::EndComments => {
            None
        }
    }
}

pub(super) fn list_field(node: &Node, field: Field) -> &[NodeId] {
    match field {
        Field::Children => &node.children,
        Field::LeadingComments => &node.leading_comments,
        Field::MiddleComments => node
            .content
            .as_ref()
            .map_or(&[], |c| c.middle_comments.as_slice()),
        Field::EndComments => &node.end_comments,
        _ => &[],
    }
}
