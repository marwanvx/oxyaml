//! Numbering of the composed nodes, for `internalNode` back references and for `Alias.resolve`.

use crate::doc::YamlDocument;
use crate::nodes::{Node, NodeKind, Pair};
use std::collections::HashMap;

/// Position of a composed node (or pair) in the pre-order walk of its document's contents: a node, then (for a
/// pair) its key, then its value. A [`SourceId`] is only meaningful for the document whose [`Ast`](super::Ast) holds it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SourceId(pub(super) u32);

/// What `internalNode` is upstream: a node, or the `Pair` of a property.
#[derive(Clone, Copy, Debug)]
pub enum Source<'a> {
    Node(&'a Node),
    Pair(&'a Pair),
}

impl SourceId {
    /// Position in [`YamlDocument::sources`].
    #[must_use]
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

pub(super) const NONE: u32 = u32::MAX;

/// Pre-order table of a document's nodes: the source of each index, the size of its subtree and, for an alias, the
/// index of the node `Alias.resolve(doc)` finds.
pub(super) struct Entry<'a> {
    pub source: Source<'a>,
    pub end: u32,
    pub alias_target: u32,
}

pub(super) struct Index<'a> {
    pub entries: Vec<Entry<'a>>,
}

impl<'a> Index<'a> {
    pub fn build(root: &'a Node) -> Self {
        let capacity = if root.is_collection() {
            // A large scalar can dominate the range of a small tree, so cap the estimate.
            let span = root
                .range
                .value_end_usize()
                .saturating_sub(root.range.start_usize());
            (span / 5).clamp(1, 4096)
        } else {
            1
        };
        let mut index = Index {
            entries: Vec::with_capacity(capacity),
        };
        index.node(root, &mut HashMap::new());
        index
    }

    fn next_id(&self) -> u32 {
        u32::try_from(self.entries.len()).unwrap_or(NONE - 1)
    }

    /// `Alias.resolve(doc)`: the last node with the alias's anchor among the anchored nodes and aliases that precede
    /// it in a pre-order visit (its own ancestors included). `anchors` holds that last node per name.
    fn node(&mut self, n: &'a Node, anchors: &mut HashMap<&'a str, u32>) {
        let idx = self.next_id();
        if let Some(a) = n.anchor.as_ref().filter(|a| !a.name.is_empty()) {
            anchors.insert(a.name.as_str(), idx);
        }
        let alias_target = match &n.kind {
            NodeKind::Alias(a) => anchors.get(a.source.as_str()).copied().unwrap_or(NONE),
            _ => NONE,
        };
        self.entries.push(Entry {
            source: Source::Node(n),
            end: idx + 1,
            alias_target,
        });
        match &n.kind {
            NodeKind::Map(m) => {
                for p in &m.items {
                    self.pair(p, anchors);
                }
            }
            NodeKind::PairSeq(s) => {
                for p in &s.items {
                    self.pair(p, anchors);
                }
            }
            NodeKind::Seq(s) => {
                for item in &s.items {
                    self.node(item, anchors);
                }
            }
            NodeKind::Alias(_) | NodeKind::Scalar(_) => return,
        }
        self.entries[idx as usize].end = self.next_id();
    }

    fn pair(&mut self, p: &'a Pair, anchors: &mut HashMap<&'a str, u32>) {
        let idx = self.next_id();
        self.entries.push(Entry {
            source: Source::Pair(p),
            end: 0,
            alias_target: NONE,
        });
        self.node(&p.key, anchors);
        if let Some(v) = &p.value {
            self.node(v, anchors);
        }
        self.entries[idx as usize].end = self.next_id();
    }
}

impl YamlDocument {
    /// `internalNode` of a converted node: the composed node or pair it came from. Walks the document once
    /// (O(nodes)); meant for the few features that need the composed node, not for loops.
    #[must_use]
    pub fn source(&self, id: SourceId) -> Option<Source<'_>> {
        let index = Index::build(self.contents.as_ref()?);
        index.entries.get(id.0 as usize).map(|entry| entry.source)
    }

    /// Every composed node and pair of the contents in [`SourceId`] order (index = id); build it once when many
    /// back references are needed.
    #[must_use]
    pub fn sources(&self) -> Vec<Source<'_>> {
        self.contents.as_ref().map_or_else(Vec::new, Node::sources)
    }
}

impl Node {
    /// Every composed node and pair in the same order used by AST conversion.
    #[must_use]
    pub fn sources(&self) -> Vec<Source<'_>> {
        Index::build(self)
            .entries
            .into_iter()
            .map(|entry| entry.source)
            .collect()
    }
}
