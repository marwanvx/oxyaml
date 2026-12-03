use std::mem;
use std::sync::Arc;

use super::PrintError;

/// Shared document node from Prettier's `document/builders/index.js`.
#[derive(Clone)]
pub struct Doc(DocRef);

#[derive(Clone)]
enum DocRef {
    Leaf(&'static Node),
    Shared(Arc<Shared>),
}

struct Shared {
    node: Node,
    depth: usize,
}

/// Symbol identity from Prettier's `document/builders/group.js`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct GroupId(pub u32);

/// Options from Prettier's `document/builders/group.js`.
#[derive(Default)]
pub struct GroupOptions {
    pub id: Option<GroupId>,
    pub should_break: bool,
    pub expanded_states: Option<Vec<Doc>>,
}

/// Alignment argument from Prettier's `document/builders/align.js`.
pub enum Align {
    Width(f64),
    Text(String),
    Root,
}

/// Line flags from Prettier's `document/builders/line.js`.
#[derive(PartialEq, Eq, Clone, Copy)]
pub(super) enum Line {
    Normal,
    Soft,
    Hard,
    Literal,
}

impl Line {
    pub(super) fn hard(self) -> bool {
        matches!(self, Self::Hard | Self::Literal)
    }
}

/// Document discriminants from Prettier's `document/builders/types.js`.
pub(super) enum Node {
    String(String),
    Array(Vec<Doc>),
    Align(Align, Doc),
    BreakParent,
    Fill(Vec<Doc>),
    Group {
        contents: Doc,
        options: GroupOptions,
    },
    IfBreak {
        contents: [Doc; 2],
        group_id: Option<GroupId>,
    },
    Indent(Doc),
    IndentIfBreak {
        contents: Doc,
        group_id: Option<GroupId>,
        negate: bool,
    },
    Label(Arc<LabelValue>, Doc),
    Line(Line),
    LineSuffix(Doc),
    LineSuffixBoundary,
    Trim,
}

/// Metadata from Prettier's `document/builders/label.js`.
pub(super) struct LabelValue(serde_json::Value);

impl Drop for LabelValue {
    fn drop(&mut self) {
        use serde_json::Value;
        // Arbitrary metadata can be nested independently of the document itself.
        let mut pending = vec![mem::take(&mut self.0)];
        while let Some(value) = pending.pop() {
            match value {
                Value::Array(children) => pending.extend(children),
                Value::Object(children) => pending.extend(children.into_values()),
                _ => {}
            }
        }
    }
}

impl Doc {
    pub(super) fn new(node: Node) -> Self {
        let mut depth = node
            .get_doc_parts()
            .iter()
            .map(Self::depth)
            .max()
            .unwrap_or(0);
        if let Node::Group { contents, .. } = &node {
            depth = depth.max(contents.depth());
        }
        Self(DocRef::Shared(Arc::new(Shared {
            node,
            depth: depth.saturating_add(1),
        })))
    }

    pub(super) fn node(&self) -> &Node {
        match &self.0 {
            DocRef::Leaf(node) => node,
            DocRef::Shared(shared) => &shared.node,
        }
    }

    pub(super) fn depth(&self) -> usize {
        match &self.0 {
            DocRef::Leaf(_) => 1,
            DocRef::Shared(shared) => shared.depth,
        }
    }

    /// The implicit concatenation in Prettier's `document/builders/index.js`.
    pub fn array(parts: Vec<Self>) -> Self {
        Self::new(Node::Array(parts))
    }
}

static EMPTY: Node = Node::String(String::new());

impl Default for Doc {
    fn default() -> Self {
        Self(DocRef::Leaf(&EMPTY))
    }
}

impl From<String> for Doc {
    fn from(text: String) -> Self {
        if text.is_empty() {
            Self::default()
        } else {
            Self::new(Node::String(text))
        }
    }
}

impl From<&str> for Doc {
    fn from(text: &str) -> Self {
        Self::from(text.to_owned())
    }
}

impl Drop for Doc {
    fn drop(&mut self) {
        // Dropping a document rejected by the depth check must also be stack-safe.
        let empty = DocRef::Leaf(&EMPTY);
        let DocRef::Shared(shared) = mem::replace(&mut self.0, empty.clone()) else {
            return;
        };
        let mut current = Arc::into_inner(shared);
        let mut pending = Vec::new();
        loop {
            if let Some(shared) = current {
                match shared.node {
                    Node::Array(parts) | Node::Fill(parts) => pending.extend(parts),
                    Node::Group { contents, options } => {
                        pending.push(contents);
                        pending.extend(options.expanded_states.into_iter().flatten());
                    }
                    Node::IfBreak { contents, .. } => pending.extend(contents),
                    Node::Align(_, contents)
                    | Node::Indent(contents)
                    | Node::IndentIfBreak { contents, .. }
                    | Node::Label(_, contents)
                    | Node::LineSuffix(contents) => pending.push(contents),
                    _ => {}
                }
            }
            let Some(mut doc) = pending.pop() else { break };
            current = match mem::replace(&mut doc.0, empty.clone()) {
                DocRef::Shared(shared) => Arc::into_inner(shared),
                DocRef::Leaf(_) => None,
            };
        }
    }
}

/// `align` from Prettier's `document/builders/align.js`.
pub fn align(n: Align, contents: Doc) -> Doc {
    Doc::new(Node::Align(n, contents))
}

/// `dedentToRoot` from Prettier's `document/builders/align.js`.
pub fn dedent_to_root(contents: Doc) -> Doc {
    align(Align::Width(f64::NEG_INFINITY), contents)
}

/// `markAsRoot` from Prettier's `document/builders/align.js`.
pub fn mark_as_root(contents: Doc) -> Doc {
    align(Align::Root, contents)
}

/// `dedent` from Prettier's `document/builders/align.js`.
pub fn dedent(contents: Doc) -> Doc {
    align(Align::Width(-1.0), contents)
}

/// `breakParent` from Prettier's `document/builders/break-parent.js`.
pub const BREAK_PARENT: Doc = Doc(DocRef::Leaf(&Node::BreakParent));

/// `fill` from Prettier's `document/builders/fill.js`.
pub fn fill(parts: Vec<Doc>) -> Doc {
    Doc::new(Node::Fill(parts))
}

/// `group` from Prettier's `document/builders/group.js`.
pub fn group(contents: Doc, options: GroupOptions) -> Doc {
    Doc::new(Node::Group { contents, options })
}

/// `conditionalGroup` from Prettier's `document/builders/group.js`.
///
/// # Errors
///
/// Returns an error when no states are supplied.
pub fn conditional_group(states: Vec<Doc>, mut options: GroupOptions) -> Result<Doc, PrintError> {
    let contents = states
        .first()
        .ok_or(PrintError::EmptyExpandedStates)?
        .clone();
    options.expanded_states = Some(states);
    Ok(group(contents, options))
}

/// `ifBreak` from Prettier's `document/builders/if-break.js`.
pub fn if_break(break_contents: Doc, flat_contents: Doc, group_id: Option<GroupId>) -> Doc {
    Doc::new(Node::IfBreak {
        contents: [break_contents, flat_contents],
        group_id,
    })
}

/// `indent` from Prettier's `document/builders/indent.js`.
pub fn indent(contents: Doc) -> Doc {
    Doc::new(Node::Indent(contents))
}

/// `indentIfBreak` from Prettier's `document/builders/indent-if-break.js`.
pub fn indent_if_break(contents: Doc, group_id: Option<GroupId>, negate: bool) -> Doc {
    Doc::new(Node::IndentIfBreak {
        contents,
        group_id,
        negate,
    })
}

/// `join` from Prettier's `document/builders/join.js`, returning the joined parts for `fill`.
pub fn join_parts(separator: &Doc, docs: impl IntoIterator<Item = Doc>) -> Vec<Doc> {
    let mut parts = Vec::new();
    for doc in docs {
        if !parts.is_empty() {
            parts.push(separator.clone());
        }
        parts.push(doc);
    }
    parts
}

/// `join` from Prettier's `document/builders/join.js`.
pub fn join(separator: &Doc, docs: impl IntoIterator<Item = Doc>) -> Doc {
    Doc::array(join_parts(separator, docs))
}

/// `label` from Prettier's `document/builders/label.js`.
pub fn label(label: serde_json::Value, contents: Doc) -> Doc {
    let truthy = match &label {
        serde_json::Value::Null => false,
        serde_json::Value::Bool(value) => *value,
        serde_json::Value::Number(value) => value.as_f64() != Some(0.0),
        serde_json::Value::String(value) => !value.is_empty(),
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => true,
    };
    if truthy {
        Doc::new(Node::Label(Arc::new(LabelValue(label)), contents))
    } else {
        contents
    }
}

/// `line` from Prettier's `document/builders/line.js`.
pub const LINE: Doc = Doc(DocRef::Leaf(&Node::Line(Line::Normal)));
/// `softline` from Prettier's `document/builders/line.js`.
pub const SOFTLINE: Doc = Doc(DocRef::Leaf(&Node::Line(Line::Soft)));
/// `hardlineWithoutBreakParent` from Prettier's `document/builders/line.js`.
pub const HARDLINE_WITHOUT_BREAK_PARENT: Doc = Doc(DocRef::Leaf(&Node::Line(Line::Hard)));
/// `hardline` from Prettier's `document/builders/line.js`.
pub fn hardline() -> Doc {
    Doc::array(vec![HARDLINE_WITHOUT_BREAK_PARENT, BREAK_PARENT])
}
/// `literallineWithoutBreakParent` from Prettier's `document/builders/line.js`.
pub const LITERALLINE_WITHOUT_BREAK_PARENT: Doc = Doc(DocRef::Leaf(&Node::Line(Line::Literal)));
/// `literalline` from Prettier's `document/builders/line.js`.
pub fn literalline() -> Doc {
    Doc::array(vec![LITERALLINE_WITHOUT_BREAK_PARENT, BREAK_PARENT])
}

/// `lineSuffix` from Prettier's `document/builders/line-suffix.js`.
pub fn line_suffix(contents: Doc) -> Doc {
    Doc::new(Node::LineSuffix(contents))
}

/// `lineSuffixBoundary` from Prettier's `document/builders/line-suffix-boundary.js`.
pub const LINE_SUFFIX_BOUNDARY: Doc = Doc(DocRef::Leaf(&Node::LineSuffixBoundary));

/// `trim` from Prettier's `document/builders/trim.js`.
pub const TRIM: Doc = Doc(DocRef::Leaf(&Node::Trim));
