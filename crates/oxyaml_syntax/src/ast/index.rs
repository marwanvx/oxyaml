//! Numbering of the composed nodes, for `internalNode` back references and for `Alias.resolve`.

use crate::doc::YamlDocument;
use crate::nodes::{Node, NodeKind, Pair};
use crate::fx_hash::FxHashMap;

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
pub(super) struct Index<'a> {
    pub src: Vec<Source<'a>>,
    pub size: Vec<u32>,
    pub alias_target: Vec<u32>,
}

impl<'a> Index<'a> {
    pub fn build(root: &'a Node) -> Self {
        // A node takes at least a few bytes of source: reserve for the usual case, grow for the rest.
        let guess = (root.range.end_usize() / 8).clamp(16, 1 << 20);
        let mut index = Index {
            src: Vec::with_capacity(guess),
            size: Vec::with_capacity(guess),
            alias_target: Vec::with_capacity(guess),
        };
        index.node(root, &mut FxHashMap::default());
        index
    }

    fn push(&mut self, s: Source<'a>) -> u32 {
        let idx = u32::try_from(self.src.len()).unwrap_or(NONE - 1);
        self.src.push(s);
        self.size.push(0);
        self.alias_target.push(NONE);
        idx
    }

    fn finish(&mut self, idx: u32) {
        self.size[idx as usize] = u32::try_from(self.src.len()).unwrap_or(NONE - 1) - idx;
    }

    /// `Alias.resolve(doc)`: the last node with the alias's anchor among the anchored nodes and aliases that precede
    /// it in a pre-order visit (its own ancestors included). `anchors` holds that last node per name.
    fn node(&mut self, n: &'a Node, anchors: &mut FxHashMap<&'a str, u32>) {
        let idx = self.push(Source::Node(n));
        if let Some(a) = n.anchor().filter(|a| !a.name.is_empty()) {
            anchors.insert(a.name.as_str(), idx);
        }
        match &n.kind {
            NodeKind::Alias(a) => {
                if let Some(&t) = anchors.get(a.source.as_str()) {
                    self.alias_target[idx as usize] = t;
                }
            }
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
            NodeKind::Scalar(_) => {}
        }
        self.finish(idx);
    }

    fn pair(&mut self, p: &'a Pair, anchors: &mut FxHashMap<&'a str, u32>) {
        let idx = self.push(Source::Pair(p));
        self.node(&p.key, anchors);
        if let Some(v) = &p.value {
            self.node(v, anchors);
        }
        self.finish(idx);
    }
}

impl YamlDocument {
    /// `internalNode` of a converted node: the composed node or pair it came from. Walks the document once
    /// (O(nodes)); meant for the few features that need the composed node, not for loops.
    #[must_use]
    pub fn source(&self, id: SourceId) -> Option<Source<'_>> {
        let index = Index::build(self.contents.as_ref()?);
        index.src.get(id.0 as usize).copied()
    }

    /// Every composed node and pair of the contents in [`SourceId`] order (index = id); build it once when many
    /// back references are needed.
    #[must_use]
    pub fn sources(&self) -> Vec<Source<'_>> {
        self.contents
            .as_ref()
            .map_or_else(Vec::new, |c| Index::build(c).src)
    }
}
