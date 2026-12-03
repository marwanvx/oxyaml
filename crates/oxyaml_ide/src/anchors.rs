//! Shared YAML document, position lookup (`parser/yaml-documents.js`, `utils/arrUtils.js`) and anchor/alias
//! resolution (`Alias.resolve`, `yamlRename.js`, `services/validation/unused-anchors.js`).

use std::collections::HashMap;

use oxyaml_syntax::{
    Anchor, ColumnUnit, Node, NodeKind, Pair, ParsedFile, ScalarValue, TextSize, YamlDocument,
    js_trim,
};

use crate::doc_text::{Text, to_size};

/// A JS exception thrown when reading CST tokens on an unsupported node (e.g. a flow sequence's `start`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Thrown;

/// What `path[path.length - 1]` of yaml's `visit` is for a node.
#[derive(Clone, Copy)]
pub(crate) enum Parent<'a> {
    /// The document itself (no `srcToken`).
    Document,
    /// A pair; its `srcToken` is the CST collection item.
    Pair(&'a Pair),
    /// A block sequence; its `srcToken` is the block-seq token with its items.
    BlockSeq(&'a [Node]),
    /// A flow sequence; its `srcToken` is the flow-collection token.
    FlowSeq,
    /// A pair of a `!!pairs` or `!!omap` (rebuilt without a `srcToken` upstream).
    Other,
}

pub(crate) enum AnchorEntry<'a> {
    Anchored {
        node: &'a Node,
        parent: Parent<'a>,
    },
    Alias {
        node: &'a Node,
        resolved: Option<usize>,
    },
}

/// Pre-order index of every non-empty anchor and every alias in one [`YamlDocument`], with each alias resolved as
/// `Alias.resolve(doc)` does (the last anchored node before it in visit order with the same name).
pub(crate) struct AnchorIndex<'a> {
    entries: Vec<AnchorEntry<'a>>,
}

impl<'a> AnchorIndex<'a> {
    pub(crate) fn build(document: &'a YamlDocument) -> Self {
        let mut entries = Vec::new();
        let mut latest: HashMap<&'a str, usize> = HashMap::new();
        let mut work: Vec<(&'a Node, Parent<'a>)> = Vec::new();
        if let Some(root) = &document.contents {
            work.push((root, Parent::Document));
        }
        while let Some((node, parent)) = work.pop() {
            match &node.kind {
                NodeKind::Alias(alias) => {
                    let resolved = latest.get(alias.source.as_str()).copied();
                    entries.push(AnchorEntry::Alias { node, resolved });
                }
                kind => {
                    if let Some(anchor) = node.anchor.as_ref().filter(|a| !a.name.is_empty()) {
                        let idx = entries.len();
                        latest.insert(anchor.name.as_str(), idx);
                        entries.push(AnchorEntry::Anchored { node, parent });
                    }
                    match kind {
                        NodeKind::Map(map) => push_pairs(&mut work, &map.items, false),
                        NodeKind::PairSeq(seq) => push_pairs(&mut work, &seq.items, true),
                        NodeKind::Seq(seq) => {
                            let child_parent = if seq.flow {
                                Parent::FlowSeq
                            } else {
                                Parent::BlockSeq(&seq.items)
                            };
                            work.extend(seq.items.iter().rev().map(|item| (item, child_parent)));
                        }
                        NodeKind::Scalar(_) | NodeKind::Alias(_) => {}
                    }
                }
            }
        }
        Self { entries }
    }

    pub(crate) fn entries(&self) -> &[AnchorEntry<'a>] {
        &self.entries
    }

    pub(crate) fn node(&self, index: usize) -> &'a Node {
        match self.entries[index] {
            AnchorEntry::Anchored { node, .. } | AnchorEntry::Alias { node, .. } => node,
        }
    }

    pub(crate) fn resolve_alias(&self, alias: &Node) -> Option<usize> {
        self.entries.iter().find_map(|entry| match entry {
            AnchorEntry::Alias { node, resolved, .. } if std::ptr::eq(*node, alias) => *resolved,
            _ => None,
        })
    }

    pub(crate) fn find_anchored(&self, target: &Node) -> Option<usize> {
        self.entries.iter().position(|entry| {
            matches!(entry, AnchorEntry::Anchored { node, .. } if std::ptr::eq(*node, target))
        })
    }

    /// Anchor CST token for an [`AnchorEntry::Anchored`] entry. When `check_node_token` is true (`yamlRename.js`),
    /// falls back to `node.srcToken` if the parent yielded nothing, which throws on a flow collection (`isCollectionItem`
    /// sees `token.start`).
    pub(crate) fn anchor_token(
        &self,
        index: usize,
        check_node_token: bool,
    ) -> Result<Option<&'a Anchor>, Thrown> {
        let AnchorEntry::Anchored { node, parent } = self.entries[index] else {
            return Ok(None);
        };
        if let Some(found) = parent_anchor_token(parent, node)? {
            return Ok(Some(found));
        }
        if check_node_token && node.is_flow() {
            return Err(Thrown);
        }
        Ok(None)
    }
}

/// Pushes the key and value of every pair so that they pop in order (the first pair's key first).
fn push_pairs<'a>(work: &mut Vec<(&'a Node, Parent<'a>)>, pairs: &'a [Pair], in_pairs_seq: bool) {
    for pair in pairs.iter().rev() {
        let parent = if in_pairs_seq {
            Parent::Other
        } else {
            Parent::Pair(pair)
        };
        if let Some(value) = &pair.value {
            work.push((value, parent));
        }
        work.push((&pair.key, parent));
    }
}

/// An empty node the composer made up (`composeEmptyNode`): it has no `srcToken`.
fn is_empty_node(node: &Node) -> bool {
    node.as_scalar().is_some() && node.range.start == node.range.value_end
}

fn parent_anchor_token<'a>(
    parent: Parent<'a>,
    node: &'a Node,
) -> Result<Option<&'a Anchor>, Thrown> {
    match parent {
        Parent::Document | Parent::Other => Ok(None),
        Parent::Pair(pair) => Ok(pair
            .key
            .anchor
            .as_ref()
            .or_else(|| pair.value.as_ref().and_then(|value| value.anchor.as_ref()))),
        Parent::BlockSeq(items) => {
            if is_empty_node(node) {
                Ok(items
                    .iter()
                    .find(|item| is_empty_node(item) && item.anchor.is_some())
                    .and_then(|item| item.anchor.as_ref()))
            } else {
                Ok(node.anchor.as_ref())
            }
        }
        Parent::FlowSeq => Err(Thrown),
    }
}

/// `matchOffsetToDocument(offset, yamlDocuments)` (`utils/arrUtils.js`).
pub(crate) fn match_offset_to_document(
    offset: TextSize,
    file: &ParsedFile,
) -> Option<&YamlDocument> {
    for doc in &file.documents {
        if doc.range.start <= offset && doc.range.end >= offset {
            return Some(doc);
        }
    }
    if file.documents.len() == 1 {
        return Some(&file.documents[0]);
    }
    None
}

/// `SingleYAMLDocument.getNodeFromPosition(positionOffset, textBuffer)` (`parser/yaml-documents.js`).
pub(crate) fn node_from_position<'a>(
    document: &'a YamlDocument,
    text: Text<'_>,
    offset: usize,
) -> Option<&'a Node> {
    let position = text.position_at(offset);
    let line_content = text
        .line_with_break(position.line as usize)
        .unwrap_or_else(|| text.text());
    if js_trim(line_content).is_empty() {
        return find_closest_node(document, text, offset);
    }

    let line_start = text.line_start(position.line as usize);
    let line_end = line_start + line_content.len();
    let snapped = usize::from(text.line_index().snap(text.text(), to_size(offset)));
    let text_after = text.text().get(snapped..line_end).unwrap_or("");
    let spaces_after = text_after.strip_suffix('\n').unwrap_or(text_after);
    let are_only_spaces = !spaces_after.is_empty() && spaces_after.bytes().all(|b| b == b' ');
    let count_spaces = spaces_after.len();

    let mut closest: Option<&'a Node> = None;
    if let Some(root) = &document.contents {
        visit_position(root, offset, are_only_spaces, count_spaces, &mut closest);
    }
    closest
}

fn visit_position<'a>(
    node: &'a Node,
    offset: usize,
    are_only_spaces: bool,
    count_spaces: usize,
    closest: &mut Option<&'a Node>,
) {
    let is_null_on_line = are_only_spaces
        && offset + count_spaces == usize::from(node.range.end)
        && matches!(&node.kind, NodeKind::Scalar(s) if matches!(s.value, ScalarValue::Null));
    if (usize::from(node.range.start) <= offset && offset <= usize::from(node.range.value_end))
        || is_null_on_line
    {
        *closest = Some(node);
        match &node.kind {
            NodeKind::Map(map) => {
                visit_pairs(&map.items, offset, are_only_spaces, count_spaces, closest);
            }
            NodeKind::PairSeq(seq) => {
                visit_pairs(&seq.items, offset, are_only_spaces, count_spaces, closest);
            }
            NodeKind::Seq(seq) => {
                for item in &seq.items {
                    visit_position(item, offset, are_only_spaces, count_spaces, closest);
                }
            }
            NodeKind::Scalar(_) | NodeKind::Alias(_) => {}
        }
    }
}

fn visit_pairs<'a>(
    pairs: &'a [Pair],
    offset: usize,
    are_only_spaces: bool,
    count_spaces: usize,
    closest: &mut Option<&'a Node>,
) {
    for pair in pairs {
        visit_position(&pair.key, offset, are_only_spaces, count_spaces, closest);
        if let Some(value) = &pair.value {
            visit_position(value, offset, are_only_spaces, count_spaces, closest);
        }
    }
}

#[derive(Clone, Copy)]
enum YamlNode<'a> {
    Node(&'a Node),
    Pair(&'a Pair),
}

fn find_closest_node<'a>(
    document: &'a YamlDocument,
    text: Text<'_>,
    offset: usize,
) -> Option<&'a Node> {
    let mut offset_diff = usize::from(document.range.end);
    let mut max_offset = usize::from(document.range.start);
    let mut closest: Option<&'a Node> = None;

    if let Some(root) = &document.contents {
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            let start = usize::from(node.range.start);
            let value_end = usize::from(node.range.value_end);
            if max_offset <= start && value_end <= offset {
                let abs_diff = offset - value_end;
                if abs_diff <= offset_diff {
                    offset_diff = abs_diff;
                    max_offset = start;
                    closest = Some(node);
                }
            }
            match &node.kind {
                NodeKind::Map(map) => {
                    for pair in map.items.iter().rev() {
                        if let Some(v) = &pair.value {
                            stack.push(v);
                        }
                        stack.push(&pair.key);
                    }
                }
                NodeKind::PairSeq(seq) => {
                    for pair in seq.items.iter().rev() {
                        if let Some(v) = &pair.value {
                            stack.push(v);
                        }
                        stack.push(&pair.key);
                    }
                }
                NodeKind::Seq(seq) => stack.extend(seq.items.iter().rev()),
                NodeKind::Scalar(_) | NodeKind::Alias(_) => {}
            }
        }
    }

    if let Some(node) = closest
        && matches!(&node.kind, NodeKind::Scalar(s) if matches!(s.value, ScalarValue::Null))
    {
        return Some(node);
    }

    let position = text.position_at(offset);
    let line_start = text.line_start(position.line as usize);
    let char_byte = text.offset_at(position);
    let prefix = text.text().get(line_start..char_byte).unwrap_or("");
    let mut indentation = 0_u32;
    for ch in prefix.chars() {
        if ch != ' ' && ch != '\t' {
            break;
        }
        let width = match text.unit() {
            ColumnUnit::Utf8 => ch.len_utf8(),
            ColumnUnit::Utf16 => ch.len_utf16(),
        };
        indentation += u32::try_from(width).unwrap_or(1);
    }

    if indentation == position.col {
        return match proper_parent_by_indentation(
            document,
            indentation,
            closest.map(YamlNode::Node),
            text,
            None,
            None,
        ) {
            Some(YamlNode::Node(node)) => Some(node),
            _ => None,
        };
    }

    closest
}

fn proper_parent_by_indentation<'a>(
    document: &'a YamlDocument,
    indentation: u32,
    node: Option<YamlNode<'a>>,
    text: Text<'_>,
    current_line: Option<&str>,
    root_parent: Option<&'a Pair>,
) -> Option<YamlNode<'a>> {
    let Some(node) = node else {
        return document.contents.as_ref().map(YamlNode::Node);
    };
    let configured_indentation = 2_u32;
    match node {
        YamlNode::Node(n) => {
            let position = text.position_at(n.range.start);
            let line_content = text
                .line_with_break(position.line as usize)
                .unwrap_or_else(|| text.text());
            let trimmed_line = js_trim(line_content);
            let cur = current_line
                .filter(|s| !s.is_empty())
                .unwrap_or(trimmed_line);
            let mut pos_char = position.col;
            if cur.starts_with('-') && indentation == configured_indentation && cur == trimmed_line
            {
                pos_char += indentation;
            }
            if pos_char > indentation && pos_char > 0 {
                if let Some(parent) = get_parent(document, YamlNode::Node(n)) {
                    return proper_parent_by_indentation(
                        document,
                        indentation,
                        Some(parent),
                        text,
                        Some(cur),
                        root_parent,
                    );
                }
            } else if pos_char < indentation {
                if let Some(YamlNode::Pair(p)) = get_parent(document, YamlNode::Node(n))
                    && let Some(v) = &p.value
                {
                    return Some(YamlNode::Node(v));
                }
                if let Some(p) = root_parent
                    && let Some(v) = &p.value
                {
                    return Some(YamlNode::Node(v));
                }
            }
            Some(YamlNode::Node(n))
        }
        YamlNode::Pair(p) => {
            let parent = get_parent(document, YamlNode::Pair(p));
            proper_parent_by_indentation(document, indentation, parent, text, current_line, Some(p))
        }
    }
}

fn get_parent<'a>(document: &'a YamlDocument, target: YamlNode<'a>) -> Option<YamlNode<'a>> {
    let root = document.contents.as_ref()?;
    if matches!(target, YamlNode::Node(n) if std::ptr::eq(root, n)) {
        return None;
    }
    let mut stack: Vec<(YamlNode<'a>, Option<YamlNode<'a>>)> = vec![(YamlNode::Node(root), None)];
    while let Some((cur, parent)) = stack.pop() {
        let matched = match (cur, target) {
            (YamlNode::Node(a), YamlNode::Node(b)) => std::ptr::eq(a, b),
            (YamlNode::Pair(a), YamlNode::Pair(b)) => std::ptr::eq(a, b),
            _ => false,
        };
        if matched {
            return parent;
        }
        match cur {
            YamlNode::Node(n) => match &n.kind {
                NodeKind::Map(m) => {
                    for p in m.items.iter().rev() {
                        stack.push((YamlNode::Pair(p), Some(cur)));
                    }
                }
                NodeKind::PairSeq(s) => {
                    for p in s.items.iter().rev() {
                        stack.push((YamlNode::Pair(p), Some(cur)));
                    }
                }
                NodeKind::Seq(s) => {
                    for item in s.items.iter().rev() {
                        stack.push((YamlNode::Node(item), Some(cur)));
                    }
                }
                NodeKind::Scalar(_) | NodeKind::Alias(_) => {}
            },
            YamlNode::Pair(p) => {
                if let Some(v) = &p.value {
                    stack.push((YamlNode::Node(v), Some(cur)));
                }
                stack.push((YamlNode::Node(&p.key), Some(cur)));
            }
        }
    }
    None
}
