//! The composed node tree. Port of the node classes of eemeli/yaml 2.8.3 `src/nodes/` that the composer builds
//! (`Scalar`, `YAMLMap`, `YAMLSeq`, `Pair`, `Alias`) without the JS mutation, `toJS` and stringify API.
//!
//! A `Node` holds what upstream's `NodeBase` and `Collection` carry: `range`, `tag`, `anchor`, comments and
//! `spaceBefore`. Offsets are UTF-8 byte offsets.

use crate::js::{JsString, JsValue};
use crate::schema::CustomReturnType;
use std::ops::{Deref, DerefMut};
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
    /// The value as JS prints it: a value that cannot be a key (a buffer, a date, a symbol) is the empty string.
    #[must_use]
    pub fn js_value(&self) -> JsValue {
        match self {
            Self::Null => JsValue::Null,
            Self::Undefined => JsValue::Undefined,
            Self::Bool(b) => JsValue::Bool(*b),
            Self::Number(n) => JsValue::Number(*n),
            Self::String(s) => JsValue::String(s.clone()),
            Self::LoneSurrogateString(u) => JsValue::String(String::from_utf16_lossy(u)),
            // not reproduced: a Buffer prints its bytes as UTF-8, a Date prints in the local time zone, a Symbol throws
            Self::Binary(_) | Self::Timestamp(_) | Self::MergeKey => JsValue::String(String::new()),
        }
    }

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

/// How a scalar's CST `srcToken` gives its length for yls's key-order validator (`start + srcToken.source.length`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ScalarSrcKind {
    /// Synthetic empty node (`composeEmptyNode`): no `srcToken`.
    None,
    /// Flow scalar token (`source` starts at `range.start`, length in UTF-8 bytes).
    Flow,
    /// Block scalar token (`source` is the body after the header, length in UTF-16 units).
    Block,
}

/// What a collection's `srcToken` carries for yls's style validator (`node.srcToken?.type === 'flow-collection'` and
/// `node.srcToken.end[0]?.offset`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FlowToken {
    /// Not a `flow-collection` token (a block collection, or an implicit single-pair map inside a flow sequence).
    None,
    /// A `flow-collection` token whose `end` array is empty (unclosed): reading `end[0].offset` throws in yls.
    Unclosed,
    /// A `flow-collection` token whose first `end` token sits at this byte offset.
    End(TextSize),
}

/// Packed tag of [`FlowToken`] stored in the tail padding of `Map`/`Seq`/`PairSeq`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum FlowTokenState {
    None,
    Unclosed,
    End,
}

impl FlowTokenState {
    pub(crate) fn from_end(end: Option<usize>) -> (Self, TextSize) {
        match end {
            None => (Self::Unclosed, TextSize::new(0)),
            Some(offset) => (Self::End, text_size(offset)),
        }
    }

    fn unpack(self, end: TextSize) -> FlowToken {
        match self {
            Self::None => FlowToken::None,
            Self::Unclosed => FlowToken::Unclosed,
            Self::End => FlowToken::End(end),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Scalar {
    pub value: ScalarValue,
    pub style: Option<ScalarStyle>,
    /// upstream's `scalar.source`: the text the value was resolved from. Only kept where the AST converter reads it
    /// (a value that is not a string, number or null: booleans, `!!binary`, `!!timestamp`, `<<`, empty `!include`).
    pub source: Option<Box<JsString>>,
    pub(crate) src_token_kind: ScalarSrcKind,
    pub(crate) src_token_len: TextSize,
}

/// `YAMLMap`: `items` are pairs; `flow` is true for `{ }`.
#[derive(Clone, PartialEq, Debug)]
pub struct Map {
    pub items: Vec<Pair>,
    pub flow: bool,
    pub(crate) flow_token_state: FlowTokenState,
    pub(crate) flow_end: TextSize,
}

impl Map {
    /// Flow-collection `srcToken` info for yls's style validator.
    #[must_use]
    pub fn flow_token(&self) -> FlowToken {
        self.flow_token_state.unpack(self.flow_end)
    }
}

/// `YAMLSeq`.
#[derive(Clone, PartialEq, Debug)]
pub struct Seq {
    pub items: Vec<Node>,
    pub flow: bool,
    pub(crate) flow_token_state: FlowTokenState,
    pub(crate) flow_end: TextSize,
}

impl Seq {
    /// Flow-collection `srcToken` info for yls's style validator.
    #[must_use]
    pub fn flow_token(&self) -> FlowToken {
        self.flow_token_state.unpack(self.flow_end)
    }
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
    pub(crate) flow_token_state: FlowTokenState,
    pub(crate) flow_end: TextSize,
}

impl PairSeq {
    /// Flow-collection `srcToken` info for yls's style validator.
    #[must_use]
    pub fn flow_token(&self) -> FlowToken {
        self.flow_token_state.unpack(self.flow_end)
    }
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

/// Metadata present only on tagged, anchored or commented nodes.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct NodeMetadata {
    /// Resolved tag name (`tag:yaml.org,2002:map`, `!local`, ...); `None` when the node has no explicit tag.
    pub tag: Option<String>,
    pub anchor: Option<Anchor>,
    /// Comment after the node (`node.comment`); never empty.
    pub comment: Option<String>,
    /// Comment lines before the node (`node.commentBefore`); never empty.
    pub comment_before: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub range: NodeRange,
    pub(crate) metadata: Option<Box<NodeMetadata>>,
    pub space_before: bool,
    /// The `returnType` of the yls custom tag that resolved this node (`customTagReturnType`).
    pub custom_tag_return_type: Option<CustomReturnType>,
    pub kind: NodeKind,
}

impl Deref for Node {
    type Target = NodeMetadata;

    fn deref(&self) -> &Self::Target {
        static EMPTY: NodeMetadata = NodeMetadata {
            tag: None,
            anchor: None,
            comment: None,
            comment_before: None,
        };
        self.metadata.as_deref().unwrap_or(&EMPTY)
    }
}

impl DerefMut for Node {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.metadata.get_or_insert_with(Box::default)
    }
}

impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        self.range == other.range
            && self.space_before == other.space_before
            && self.custom_tag_return_type == other.custom_tag_return_type
            && self.kind == other.kind
            && **self == **other
    }
}

impl Node {
    /// A synthetic YAML mapping with the supplied source range.
    #[must_use]
    pub fn mapping(range: NodeRange, items: Vec<Pair>) -> Self {
        Self::new(
            range,
            NodeKind::Map(Map {
                items,
                flow: false,
                flow_token_state: FlowTokenState::None,
                flow_end: TextSize::new(0),
            }),
        )
    }

    /// A synthetic YAML scalar with the supplied source range.
    #[must_use]
    pub fn scalar(range: NodeRange, value: ScalarValue) -> Self {
        Self::new(
            range,
            NodeKind::Scalar(Scalar {
                value,
                style: None,
                source: None,
                src_token_kind: ScalarSrcKind::None,
                src_token_len: TextSize::new(0),
            }),
        )
    }

    pub(crate) fn new(range: NodeRange, kind: NodeKind) -> Self {
        Node {
            range,
            metadata: None,
            space_before: false,
            custom_tag_return_type: None,
            kind,
        }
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

    /// Byte range matching yls's `[node.srcToken.offset, node.srcToken.offset + node.srcToken.source.length]`,
    /// or `None` when `srcToken` or `srcToken.source` is missing (yls throws `TypeError`).
    #[must_use]
    pub fn source_token_range(&self, text: &str) -> Option<TextRange> {
        match &self.kind {
            NodeKind::Scalar(s) => match s.src_token_kind {
                ScalarSrcKind::None => None,
                ScalarSrcKind::Flow => Some(TextRange::at(self.range.start, s.src_token_len)),
                ScalarSrcKind::Block => {
                    let end = crate::js::advance_units(
                        text,
                        usize::from(self.range.start),
                        usize::from(s.src_token_len),
                    );
                    Some(TextRange::new(self.range.start, text_size(end)))
                }
            },
            NodeKind::Alias(_) => Some(TextRange::new(self.range.start, self.range.value_end)),
            NodeKind::Map(_) | NodeKind::Seq(_) | NodeKind::PairSeq(_) => None,
        }
    }

    /// Appends to `node.comment` as upstream does: `"a" + "\n" + "b"`, or just the text when there is none.
    pub(crate) fn append_comment(&mut self, text: &str) {
        match &mut self.comment {
            Some(c) => {
                c.push('\n');
                c.push_str(text);
            }
            None => self.comment = Some(text.to_owned()),
        }
    }
}
