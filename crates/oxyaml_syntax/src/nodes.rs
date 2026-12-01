//! The composed node tree. Port of the node classes of eemeli/yaml 2.8.3 `src/nodes/` that the composer builds
//! (`Scalar`, `YAMLMap`, `YAMLSeq`, `Pair`, `Alias`) without the JS mutation, `toJS` and stringify API.
//!
//! A `Node` holds what upstream's `NodeBase` and `Collection` carry: `range`, `tag`, `anchor`, comments and
//! `spaceBefore`. Offsets are UTF-8 byte offsets.

use crate::js::JsString;
use crate::schema::CustomReturnType;
use text_size::{TextRange, TextSize};

/// `TextSize` of a byte offset (offsets of inputs over 4 GiB saturate; the server never parses those).
#[must_use]
pub fn text_size(n: usize) -> TextSize {
    TextSize::new(u32::try_from(n).unwrap_or(u32::MAX))
}

/// `node.range` = `[start, valueEnd, nodeEnd]`: the node, its value without trailing comments, and everything it owns.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NodeRange {
    pub start: TextSize,
    pub value_end: TextSize,
    pub end: TextSize,
}

impl NodeRange {
    pub(crate) fn new(start: usize, value_end: usize, end: usize) -> Self {
        NodeRange {
            start: text_size(start),
            value_end: text_size(value_end),
            end: text_size(end),
        }
    }
    pub(crate) fn end_usize(self) -> usize {
        usize::from(self.end)
    }
    pub(crate) fn start_usize(self) -> usize {
        usize::from(self.start)
    }
    pub(crate) fn value_end_usize(self) -> usize {
        usize::from(self.value_end)
    }
}

/// The resolved value of a scalar: what JS holds in `Scalar.value` for the core schema and `!include`.
#[derive(Clone, PartialEq, Debug)]
pub enum ScalarValue {
    Null,
    Bool(bool),
    /// A JS number: `parseInt`/`parseFloat` results, `-0`, `NaN` and the infinities included.
    Number(f64),
    String(String),
    /// A JS string with an unpaired surrogate (from an escape like `"\uD800"`): its UTF-16 code units.
    /// Rust strings cannot hold one, so this is the only lossless form.
    LoneSurrogateString(Vec<u16>),
    /// `undefined`: a custom tag whose resolver returned nothing (`!include` without a value).
    Undefined,
    /// `!!binary` (a Node `Buffer`): the decoded bytes.
    Binary(Vec<u8>),
    /// `!!timestamp` (a JS `Date`): milliseconds since the epoch, `NaN` for an Invalid Date.
    Timestamp(f64),
    /// `!!merge`: upstream's `Symbol('<<')`, which is never equal to anything.
    MergeKey,
}

impl ScalarValue {
    /// JS `a === b` (`NaN !== NaN`, `0 === -0`).
    #[allow(clippy::float_cmp)] // exact comparison is the point: JS strict equality
    #[must_use]
    pub fn js_strict_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (ScalarValue::Null, ScalarValue::Null)
            | (ScalarValue::Undefined, ScalarValue::Undefined) => true,
            (ScalarValue::Bool(a), ScalarValue::Bool(b)) => a == b,
            (ScalarValue::Number(a), ScalarValue::Number(b)) => a == b,
            (ScalarValue::String(a), ScalarValue::String(b)) => a == b,
            (ScalarValue::LoneSurrogateString(a), ScalarValue::LoneSurrogateString(b)) => a == b,
            _ => false,
        }
    }
}

impl From<JsString> for ScalarValue {
    fn from(s: JsString) -> Self {
        match s {
            JsString::Valid(s) => ScalarValue::String(s),
            JsString::Lone(u) => ScalarValue::LoneSurrogateString(u),
        }
    }
}

/// `Scalar.type`: how the scalar was written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScalarStyle {
    Plain,
    QuoteSingle,
    QuoteDouble,
    BlockLiteral,
    BlockFolded,
}

impl ScalarStyle {
    /// The upstream constant, e.g. `QUOTE_DOUBLE`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            ScalarStyle::Plain => "PLAIN",
            ScalarStyle::QuoteSingle => "QUOTE_SINGLE",
            ScalarStyle::QuoteDouble => "QUOTE_DOUBLE",
            ScalarStyle::BlockLiteral => "BLOCK_LITERAL",
            ScalarStyle::BlockFolded => "BLOCK_FOLDED",
        }
    }
}

/// An anchor: `node.anchor` (the name, possibly empty) and where its `&name` token sits.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Anchor {
    pub name: String,
    pub range: TextRange,
    /// The range of the first anchor token of the node's properties: the same as `range` unless the node has
    /// several anchors (`&a &b x`, an error), where `name` and `range` are the last one's as in the composer and
    /// yls's diagnostics point at the first.
    pub first_range: TextRange,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Scalar {
    pub value: ScalarValue,
    pub style: Option<ScalarStyle>,
    /// upstream's `scalar.source`: the text the value was resolved from. Only kept where the AST converter reads it
    /// (a value that is not a string, number or null: booleans, `!!binary`, `!!timestamp`, `<<`, empty `!include`).
    pub source: Option<JsString>,
}

/// `YAMLMap`: `items` are pairs; `flow` is true for `{ }`.
#[derive(Clone, PartialEq, Debug)]
pub struct Map {
    pub items: Vec<Pair>,
    pub flow: bool,
}

/// `YAMLSeq`.
#[derive(Clone, PartialEq, Debug)]
pub struct Seq {
    pub items: Vec<Node>,
    pub flow: bool,
}

/// `Alias`: `source` is the anchor name it refers to (`*name` without the star).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Alias {
    pub source: String,
}

/// A `!!pairs` or `!!omap` sequence: its items are pairs (`resolvePairs` turns each item into one).
#[derive(Clone, PartialEq, Debug)]
pub struct PairSeq {
    pub items: Vec<Pair>,
    pub flow: bool,
}

/// `Pair`: `value` is `None` for a key without a value (`null` upstream).
#[derive(Clone, PartialEq, Debug)]
pub struct Pair {
    pub key: Node,
    pub value: Option<Node>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum NodeKind {
    Scalar(Scalar),
    Map(Map),
    Seq(Seq),
    /// `!!pairs` and `!!omap` collections.
    PairSeq(PairSeq),
    Alias(Alias),
}

/// The parts of a [`Node`] most nodes do not have, behind one pointer so that the common node stays small (a
/// document of 220k nodes holds as many [`Pair`]s, each of two nodes). An `Extras` that holds nothing is never kept.
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct Extras {
    pub tag: Option<String>,
    pub anchor: Option<Anchor>,
    pub comment: Option<String>,
    pub comment_before: Option<String>,
}

impl Extras {
    fn is_empty(&self) -> bool {
        self.tag.is_none()
            && self.anchor.is_none()
            && self.comment.is_none()
            && self.comment_before.is_none()
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Node {
    pub range: NodeRange,
    pub space_before: bool,
    /// The `returnType` of the yls custom tag that resolved this node (`customTagReturnType`).
    pub custom_tag_return_type: Option<CustomReturnType>,
    pub kind: NodeKind,
    /// `tag`, `anchor`, `comment` and `commentBefore`, read with [`Node::tag`] and its siblings.
    pub(crate) extras: Option<Box<Extras>>,
}

impl Node {
    pub(crate) fn new(range: NodeRange, kind: NodeKind) -> Self {
        Node {
            range,
            space_before: false,
            custom_tag_return_type: None,
            kind,
            extras: None,
        }
    }

    /// Resolved tag name (`tag:yaml.org,2002:map`, `!local`, ...); `None` when the node has no explicit tag.
    #[must_use]
    pub fn tag(&self) -> Option<&str> {
        self.extras.as_deref()?.tag.as_deref()
    }

    /// `node.anchor`: the anchor's name (possibly empty) and where its `&name` token sits.
    #[must_use]
    pub fn anchor(&self) -> Option<&Anchor> {
        self.extras.as_deref()?.anchor.as_ref()
    }

    /// Comment after the node (`node.comment`); never empty.
    #[must_use]
    pub fn comment(&self) -> Option<&str> {
        self.extras.as_deref()?.comment.as_deref()
    }

    /// Comment lines before the node (`node.commentBefore`); never empty.
    #[must_use]
    pub fn comment_before(&self) -> Option<&str> {
        self.extras.as_deref()?.comment_before.as_deref()
    }

    /// Runs `f` on the extras (made if need be) and drops them again when nothing is left in them.
    fn with_extras(&mut self, f: impl FnOnce(&mut Extras)) {
        f(self.extras.get_or_insert_with(Box::default));
        if self.extras.as_deref().is_some_and(Extras::is_empty) {
            self.extras = None;
        }
    }

    pub(crate) fn set_tag(&mut self, tag: Option<String>) {
        if tag.is_some() || self.extras.is_some() {
            self.with_extras(|e| e.tag = tag);
        }
    }

    pub(crate) fn set_anchor(&mut self, anchor: Option<Anchor>) {
        if anchor.is_some() || self.extras.is_some() {
            self.with_extras(|e| e.anchor = anchor);
        }
    }

    pub(crate) fn set_comment(&mut self, comment: Option<String>) {
        if comment.is_some() || self.extras.is_some() {
            self.with_extras(|e| e.comment = comment);
        }
    }

    pub(crate) fn set_comment_before(&mut self, comment: Option<String>) {
        if comment.is_some() || self.extras.is_some() {
            self.with_extras(|e| e.comment_before = comment);
        }
    }

    /// `node.commentBefore = text + "\n" + node.commentBefore`, or just the text when there is none.
    pub(crate) fn prepend_comment_before(&mut self, text: &str) {
        self.with_extras(|e| {
            e.comment_before = Some(match e.comment_before.take() {
                Some(old) => format!("{text}\n{old}"),
                None => text.to_owned(),
            });
        });
    }

    /// `node.comment = text + "\n" + node.comment`, or just the text when there is none.
    pub(crate) fn prepend_comment(&mut self, text: &str) {
        self.with_extras(|e| {
            e.comment = Some(match e.comment.take() {
                Some(old) => format!("{text}\n{old}"),
                None => text.to_owned(),
            });
        });
    }

    /// `isCollection(node)`.
    #[must_use]
    pub fn is_collection(&self) -> bool {
        matches!(
            self.kind,
            NodeKind::Map(_) | NodeKind::Seq(_) | NodeKind::PairSeq(_)
        )
    }

    /// `isScalar(node)`.
    #[must_use]
    pub fn as_scalar(&self) -> Option<&Scalar> {
        match &self.kind {
            NodeKind::Scalar(s) => Some(s),
            _ => None,
        }
    }

    /// `node.flow` of a collection.
    #[must_use]
    pub fn is_flow(&self) -> bool {
        match &self.kind {
            NodeKind::Map(m) => m.flow,
            NodeKind::Seq(s) => s.flow,
            NodeKind::PairSeq(s) => s.flow,
            _ => false,
        }
    }

    /// Appends to `node.comment` as upstream does: `"a" + "\n" + "b"`, or just the text when there is none.
    pub(crate) fn append_comment(&mut self, text: &str) {
        self.with_extras(|e| match &mut e.comment {
            Some(c) => {
                c.push('\n');
                c.push_str(text);
            }
            None => e.comment = Some(text.to_owned()),
        });
    }
}
