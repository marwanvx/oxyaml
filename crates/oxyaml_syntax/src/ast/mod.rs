//! The feature tree: yaml-language-server's JSON-like AST. Port of `parser/ast-converter.js` (the conversion,
//! in `convert`) and of the node classes of `parser/jsonDocument.js` plus the offset helpers of
//! `utils/astNodeUtils.js` (here).
//!
//! The tree lives in an arena owned by one document ([`Ast`]); nodes are addressed by [`AstId`]. Offsets and lengths
//! are UTF-8 bytes (upstream: UTF-16 units). Every feature (symbols, folding, selection, validation, completion,
//! hover) reads this tree; nothing re-derives ranges from the composed [`Node`](crate::Node)s.
//!
//! Like upstream the tree is a DAG, not a tree: an alias that was converted before (the same alias node reached
//! twice through an anchor that is itself expanded twice) returns the node of its first conversion, whose `parent` is
//! the first parent.

mod convert;
mod index;
mod key_path;
#[cfg(test)]
mod tests;

pub use convert::{MAX_AST_NODES, MAX_LEVELS, MAX_REF_COUNT};
pub use index::{Source, SourceId};
pub use key_path::{KeyPath, PathSegment};

pub(crate) use convert::convert_document;

/// `isLastLineEmpty` of yls's `parse()`: the last line of the document (after `\n`, `\r` or `\r\n`) is blank by JS `trim`.
#[must_use]
pub(crate) fn is_last_line_empty(document: &str) -> bool {
    let last = document.rsplit(['\n', '\r']).next().unwrap_or("");
    js::trim(last).is_empty()
}

use crate::js::{self, JsString, JsValue};
use crate::schema::CustomReturnType;
use text_size::{TextRange, TextSize};

/// Index of a node in its [`Ast`] arena.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct AstId(u32);

impl AstId {
    #[must_use]
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// The class of an `ASTNodeImpl` and its own fields.
#[derive(Clone, PartialEq, Debug)]
pub enum AstKind {
    /// `ObjectASTNodeImpl`: `properties` are `Property` nodes.
    Object { properties: Vec<AstId> },
    /// `ArrayASTNodeImpl`: `items`.
    Array { items: Vec<AstId> },
    /// `PropertyASTNodeImpl`: `keyNode` (always set) and `valueNode` (`None` for a key without a value, or when an alias
    /// was not expanded). `colonOffset` is never set by the converter and not kept.
    Property {
        key: Option<AstId>,
        value: Option<AstId>,
    },
    /// `StringASTNodeImpl`.
    String(JsString),
    /// `NumberASTNodeImpl`: `isInteger` is `Number.isInteger(value)`.
    Number { value: f64, is_integer: bool },
    /// `BooleanASTNodeImpl`: `source` is the text the scalar resolved from (`true`, `True`, `yes`, ...).
    Boolean { value: bool, source: JsString },
    /// `NullASTNodeImpl`.
    Null,
}

/// `ASTNodeImpl`.
#[derive(Clone, PartialEq, Debug)]
pub struct AstNode {
    pub kind: AstKind,
    pub offset: TextSize,
    pub length: TextSize,
    pub parent: Option<AstId>,
    /// `internalNode`: the composed node (or pair) this node was converted from; see [`YamlDocument::source`](crate::YamlDocument::source).
    pub source: SourceId,
    /// `customTagReturnType`. Upstream overwrites it with the alias node's (always undefined) value on every node an
    /// alias expands to, so aliased content never has one.
    pub custom_tag_return_type: Option<CustomReturnType>,
}

impl AstKind {
    /// The JS value of a scalar node (`keyNode.value`); `None` for a collection or a property.
    #[must_use]
    pub fn js_value(&self) -> Option<JsValue> {
        match self {
            Self::String(s) => Some(JsValue::String(s.to_lossy().into_owned())),
            Self::Number { value, .. } => Some(JsValue::Number(*value)),
            Self::Boolean { value, .. } => Some(JsValue::Bool(*value)),
            Self::Null => Some(JsValue::Null),
            _ => None,
        }
    }
}

impl AstNode {
    /// `type`: `object`, `array`, `property`, `string`, `number`, `boolean` or `null`.
    #[must_use]
    pub fn type_name(&self) -> &'static str {
        match self.kind {
            AstKind::Object { .. } => "object",
            AstKind::Array { .. } => "array",
            AstKind::Property { .. } => "property",
            AstKind::String(_) => "string",
            AstKind::Number { .. } => "number",
            AstKind::Boolean { .. } => "boolean",
            AstKind::Null => "null",
        }
    }

    /// `offset + length`.
    #[must_use]
    pub fn end(&self) -> TextSize {
        TextSize::new(u32::from(self.offset).saturating_add(u32::from(self.length)))
    }

    #[must_use]
    pub fn range(&self) -> TextRange {
        TextRange::new(self.offset, self.end())
    }
}

/// The converted tree of one document (`SingleYAMLDocument.root` and everything under it).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Ast {
    nodes: Vec<AstNode>,
    root: Option<AstId>,
    /// An alias was left unconverted because the conversion nested [`MAX_LEVELS`] calls deep: where upstream's JS
    /// stack overflows and `parse()` throws (docs/DIFFERENCES.md entry 10).
    levels_exceeded: bool,
}

/// `node.children`: properties of an object, items of an array, `[keyNode, valueNode?]` of a property.
#[derive(Clone, Debug)]
pub struct Children<'a> {
    slice: std::slice::Iter<'a, AstId>,
    pair: [Option<AstId>; 2],
    pair_at: usize,
}

impl Iterator for Children<'_> {
    type Item = AstId;
    fn next(&mut self) -> Option<AstId> {
        if let Some(id) = self.slice.next() {
            return Some(*id);
        }
        while self.pair_at < 2 {
            let at = self.pair_at;
            self.pair_at += 1;
            if let Some(id) = self.pair[at] {
                return Some(id);
            }
        }
        None
    }
}

impl Ast {
    /// `SingleYAMLDocument.root`: `None` for a document without contents.
    #[must_use]
    pub fn root(&self) -> Option<AstId> {
        self.root
    }

    /// True when yls's `parse()` would have thrown (a stack overflow) while converting this document.
    #[must_use]
    pub fn levels_exceeded(&self) -> bool {
        self.levels_exceeded
    }

    /// Number of nodes in the arena (shared nodes count once).
    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// # Panics
    /// `id` comes from another `Ast`.
    #[must_use]
    pub fn node(&self, id: AstId) -> &AstNode {
        &self.nodes[id.index()]
    }

    /// All nodes in creation order (a node comes after its parent).
    pub fn ids(&self) -> impl Iterator<Item = AstId> + use<> {
        let n = u32::try_from(self.nodes.len()).unwrap_or(u32::MAX);
        (0..n).map(AstId)
    }

    pub(crate) fn push(&mut self, node: AstNode) -> AstId {
        let id = AstId(u32::try_from(self.nodes.len()).unwrap_or(u32::MAX));
        self.nodes.push(node);
        id
    }

    pub(crate) fn node_mut(&mut self, id: AstId) -> &mut AstNode {
        &mut self.nodes[id.index()]
    }

    #[must_use]
    pub fn children(&self, id: AstId) -> Children<'_> {
        let (slice, pair): (&[AstId], _) = match &self.node(id).kind {
            AstKind::Object { properties } => (properties, [None, None]),
            AstKind::Array { items } => (items, [None, None]),
            AstKind::Property { key, value } => (&[], [*key, *value]),
            _ => (&[], [None, None]),
        };
        Children {
            slice: slice.iter(),
            pair,
            pair_at: 0,
        }
    }

    /// `contains(node, offset, includeRightBound)` (`utils/astNodeUtils.js`).
    #[must_use]
    pub fn contains(&self, id: AstId, offset: TextSize, include_right_bound: bool) -> bool {
        let n = self.node(id);
        let (o, end) = (u32::from(offset), u32::from(n.end()));
        (o >= u32::from(n.offset) && o <= end) || (include_right_bound && o == end)
    }

    /// `findNodeAtOffset(node, offset, includeRightBound)`: the deepest node that contains `offset`.
    #[must_use]
    pub fn find_node_at_offset(
        &self,
        id: AstId,
        offset: TextSize,
        include_right_bound: bool,
    ) -> Option<AstId> {
        if !self.contains(id, offset, include_right_bound) {
            return None;
        }
        for child in self.children(id) {
            if self.node(child).offset > offset {
                break;
            }
            if let Some(found) = self.find_node_at_offset(child, offset, include_right_bound) {
                return Some(found);
            }
        }
        Some(id)
    }

    /// `JSONDocument.getNodeFromOffset(offset, includeRightBound)`.
    #[must_use]
    pub fn node_from_offset(&self, offset: TextSize, include_right_bound: bool) -> Option<AstId> {
        self.find_node_at_offset(self.root?, offset, include_right_bound)
    }

    /// `JSONDocument.getNodeFromOffsetEndInclusive(offset)` (`ASTNodeImpl.getNodeFromOffsetEndInclusive`): among the
    /// nodes whose range contains `offset` (end included) the shortest one, the first found on a tie; else the
    /// outermost node found.
    #[must_use]
    pub fn node_from_offset_end_inclusive(&self, offset: TextSize) -> Option<AstId> {
        fn find(ast: &Ast, id: AstId, offset: u32, collector: &mut Vec<AstId>) -> Option<AstId> {
            let n = ast.node(id);
            if offset >= u32::from(n.offset) && offset <= u32::from(n.end()) {
                for child in ast.children(id) {
                    if u32::from(ast.node(child).offset) > offset {
                        break;
                    }
                    if let Some(item) = find(ast, child, offset, collector) {
                        collector.push(item);
                    }
                }
                Some(id)
            } else {
                None
            }
        }
        let root = self.root?;
        let offset = u32::from(offset);
        let mut collector = Vec::new();
        let found = find(self, root, offset, &mut collector);
        let mut best: Option<(u32, AstId)> = None;
        for id in collector {
            // upstream: length + offset - o + (o - offset) = length
            let dist = u32::from(self.node(id).length);
            if best.is_none_or(|(d, _)| dist < d) {
                best = Some((dist, id));
            }
        }
        best.map(|(_, id)| id).or(found)
    }

    /// `JSONDocument.visit(visitor)`: pre-order; the visitor returns whether to continue, and (as upstream) only the
    /// answer for the last child of a node reaches its parent's loop.
    pub fn visit(&self, mut visitor: impl FnMut(AstId, &AstNode) -> bool) {
        fn walk(ast: &Ast, id: AstId, visitor: &mut dyn FnMut(AstId, &AstNode) -> bool) -> bool {
            let mut ctn = visitor(id, ast.node(id));
            for child in ast.children(id) {
                if !ctn {
                    break;
                }
                ctn = walk(ast, child, visitor);
            }
            ctn
        }
        if let Some(root) = self.root {
            walk(self, root, &mut visitor);
        }
    }

    /// The text of a property key as a path segment: a string as is, a number, boolean or null as JS's `String(v)`;
    /// a collection (a complex key) gives the empty string.
    fn key_text(&self, key: Option<AstId>) -> String {
        key.and_then(|k| self.node(k).kind.js_value())
            .map_or_else(String::new, |v| v.to_js_string())
    }

    /// The path from the root to `id`: a key per object level, an index per array level. A property, its key and its
    /// value share one path (the one ending in the property's key). The path of an alias key (whose parent is the
    /// object, not the property) is the object's. A node shared by alias expansion has the path of its first
    /// parent.
    #[must_use]
    pub fn key_path(&self, id: AstId) -> KeyPath {
        let mut segments = Vec::new();
        let mut cur = id;
        loop {
            let n = self.node(cur);
            if let AstKind::Property { key, .. } = &n.kind {
                segments.push(PathSegment::Key(self.key_text(*key)));
            }
            let Some(parent) = n.parent else { break };
            if let AstKind::Array { items } = &self.node(parent).kind
                && let Some(i) = items.iter().position(|&x| x == cur)
            {
                segments.push(PathSegment::Index(i));
            }
            cur = parent;
        }
        segments.reverse();
        KeyPath::from_segments(segments)
    }

    /// The node at `path`: the value node of a property (the property itself when it has none), the first property
    /// of that key wins.
    #[must_use]
    pub fn node_at(&self, path: &KeyPath) -> Option<AstId> {
        let mut cur = self.root?;
        for seg in path.segments() {
            cur = match (seg, &self.node(cur).kind) {
                (PathSegment::Index(i), AstKind::Array { items }) => *items.get(*i)?,
                (PathSegment::Key(k), AstKind::Object { properties }) => {
                    let prop = properties.iter().copied().find(|&p| {
                        matches!(&self.node(p).kind, AstKind::Property { key, .. } if self.key_text(*key) == *k)
                    })?;
                    match &self.node(prop).kind {
                        AstKind::Property { value, .. } => value.unwrap_or(prop),
                        _ => prop,
                    }
                }
                _ => return None,
            };
        }
        Some(cur)
    }
}
