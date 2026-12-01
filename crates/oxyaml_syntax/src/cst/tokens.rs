//! CST token types: port of eemeli/yaml 2.8.3 `src/parse/cst.ts` (token shapes) and its `tokenType()`.

use super::lexer::{BOM, DOCUMENT, FLOW_END, SCALAR};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ty {
    ByteOrderMark,
    DocMode,
    FlowErrorEnd,
    Scalar,
    DocStart,
    DocEnd,
    Newline,
    SeqItemInd,
    ExplicitKeyInd,
    MapValueInd,
    FlowMapStart,
    FlowMapEnd,
    FlowSeqStart,
    FlowSeqEnd,
    Comma,
    Space,
    Comment,
    DirectiveLine,
    Alias,
    Anchor,
    Tag,
    SingleQuotedScalar,
    DoubleQuotedScalar,
    BlockScalarHeader,
}

impl Ty {
    pub fn as_str(self) -> &'static str {
        match self {
            Ty::ByteOrderMark => "byte-order-mark",
            Ty::DocMode => "doc-mode",
            Ty::FlowErrorEnd => "flow-error-end",
            Ty::Scalar => "scalar",
            Ty::DocStart => "doc-start",
            Ty::DocEnd => "doc-end",
            Ty::Newline => "newline",
            Ty::SeqItemInd => "seq-item-ind",
            Ty::ExplicitKeyInd => "explicit-key-ind",
            Ty::MapValueInd => "map-value-ind",
            Ty::FlowMapStart => "flow-map-start",
            Ty::FlowMapEnd => "flow-map-end",
            Ty::FlowSeqStart => "flow-seq-start",
            Ty::FlowSeqEnd => "flow-seq-end",
            Ty::Comma => "comma",
            Ty::Space => "space",
            Ty::Comment => "comment",
            Ty::DirectiveLine => "directive-line",
            Ty::Alias => "alias",
            Ty::Anchor => "anchor",
            Ty::Tag => "tag",
            Ty::SingleQuotedScalar => "single-quoted-scalar",
            Ty::DoubleQuotedScalar => "double-quoted-scalar",
            Ty::BlockScalarHeader => "block-scalar-header",
        }
    }
}

/// Identify the type of a lexer token. None for unknown tokens.
pub fn token_type(source: &str) -> Option<Ty> {
    match source {
        BOM => return Some(Ty::ByteOrderMark),
        DOCUMENT => return Some(Ty::DocMode),
        FLOW_END => return Some(Ty::FlowErrorEnd),
        SCALAR => return Some(Ty::Scalar),
        "---" => return Some(Ty::DocStart),
        "..." => return Some(Ty::DocEnd),
        "" | "\n" | "\r\n" => return Some(Ty::Newline),
        "-" => return Some(Ty::SeqItemInd),
        "?" => return Some(Ty::ExplicitKeyInd),
        ":" => return Some(Ty::MapValueInd),
        "{" => return Some(Ty::FlowMapStart),
        "}" => return Some(Ty::FlowMapEnd),
        "[" => return Some(Ty::FlowSeqStart),
        "]" => return Some(Ty::FlowSeqEnd),
        "," => return Some(Ty::Comma),
        _ => {}
    }
    match source.as_bytes().first()? {
        b' ' | b'\t' => Some(Ty::Space),
        b'#' => Some(Ty::Comment),
        b'%' => Some(Ty::DirectiveLine),
        b'*' => Some(Ty::Alias),
        b'&' => Some(Ty::Anchor),
        b'!' => Some(Ty::Tag),
        b'\'' => Some(Ty::SingleQuotedScalar),
        b'"' => Some(Ty::DoubleQuotedScalar),
        b'|' | b'>' => Some(Ty::BlockScalarHeader),
        _ => None,
    }
}

/// A `SourceToken`: `offset` is a UTF-8 byte offset.
#[derive(Clone, Copy, Debug)]
pub struct Tok<'a> {
    pub ty: Ty,
    pub offset: usize,
    pub indent: usize,
    pub source: &'a str,
}

#[derive(Debug)]
pub struct Scalar<'a> {
    pub ty: Ty, // Alias | Scalar | SingleQuotedScalar | DoubleQuotedScalar
    pub offset: usize,
    pub indent: usize,
    pub source: &'a str,
    pub end: Option<Vec<Tok<'a>>>,
}

#[derive(Debug)]
pub struct BlockScalar<'a> {
    pub offset: usize,
    pub indent: usize,
    pub props: Vec<Prop<'a>>,
    pub source: &'a str,
}

/// block-scalar props are `SourceTokens`, except that JS may push an error token into them.
#[derive(Debug)]
pub enum Prop<'a> {
    Tok(Tok<'a>),
    Node(Box<Node<'a>>),
}

#[derive(Debug)]
pub struct Document<'a> {
    pub offset: usize,
    pub start: Vec<Tok<'a>>,
    pub value: Option<Box<Node<'a>>>,
    pub end: Option<Vec<Tok<'a>>>,
}

#[derive(Debug)]
pub struct DocEnd<'a> {
    pub offset: usize,
    pub source: &'a str,
    pub end: Option<Vec<Tok<'a>>>,
}

#[derive(Debug)]
pub struct Collection<'a> {
    pub offset: usize,
    pub indent: usize,
    pub items: Vec<Item<'a>>,
}

#[derive(Debug)]
pub struct FlowCollection<'a> {
    pub offset: usize,
    pub indent: usize,
    pub start: Tok<'a>,
    pub items: Vec<Item<'a>>,
    pub end: Vec<Tok<'a>>,
}

/// JS distinguishes an absent `key`, `key: null` and a node.
#[derive(Debug)]
pub enum Key<'a> {
    Absent,
    Null,
    Node(Box<Node<'a>>),
}

#[derive(Debug)]
pub struct Item<'a> {
    pub start: Vec<Tok<'a>>,
    pub key: Key<'a>,
    pub sep: Option<Vec<Tok<'a>>>,
    pub value: Option<Box<Node<'a>>>,
    pub explicit_key: bool,
}

impl<'a> Item<'a> {
    pub fn new(start: Vec<Tok<'a>>) -> Self {
        Item {
            start,
            key: Key::Absent,
            sep: None,
            value: None,
            explicit_key: false,
        }
    }
    pub fn pair(start: Vec<Tok<'a>>, key: Key<'a>, sep: Vec<Tok<'a>>) -> Self {
        Item {
            start,
            key,
            sep: Some(sep),
            value: None,
            explicit_key: false,
        }
    }
}

#[derive(Debug)]
pub enum Node<'a> {
    /// byte-order-mark, space, comment, newline at stream level
    Source(Tok<'a>),
    Directive {
        offset: usize,
        source: &'a str,
    },
    Error {
        offset: usize,
        message: String,
        source: &'a str,
    },
    Document(Document<'a>),
    DocEnd(DocEnd<'a>),
    Scalar(Scalar<'a>),
    BlockScalar(BlockScalar<'a>),
    BlockMap(Collection<'a>),
    BlockSeq(Collection<'a>),
    Flow(FlowCollection<'a>),
}

impl<'a> Node<'a> {
    /// `'indent' in token ? token.indent : undefined`
    pub fn indent(&self) -> Option<usize> {
        match self {
            Node::Source(t) => Some(t.indent),
            Node::Scalar(s) => Some(s.indent),
            Node::BlockScalar(s) => Some(s.indent),
            Node::BlockMap(c) | Node::BlockSeq(c) => Some(c.indent),
            Node::Flow(f) => Some(f.indent),
            _ => None,
        }
    }
    pub fn is_flow_token(&self) -> bool {
        matches!(self, Node::Scalar(_) | Node::Flow(_))
    }
    /// `node.end` when it is an array.
    pub fn end_mut(&mut self) -> Option<&mut Vec<Tok<'a>>> {
        match self {
            Node::Scalar(s) => s.end.as_mut(),
            Node::Flow(f) => Some(&mut f.end),
            Node::Document(d) => d.end.as_mut(),
            Node::DocEnd(d) => d.end.as_mut(),
            _ => None,
        }
    }
}

pub fn includes_token(list: &[Tok<'_>], ty: Ty) -> bool {
    list.iter().any(|t| t.ty == ty)
}

// ---- iterative drop -------------------------------------------------------------------------------------
// A derived drop recurses once per nesting level; "- - - - ..." (100k levels) overflows the 8 MiB stack.
// These Drop impls dismantle nested nodes with an explicit worklist instead.

fn take_children<'a>(items: Vec<Item<'a>>, work: &mut Vec<Node<'a>>) {
    for it in items {
        if let Key::Node(k) = it.key {
            work.push(*k);
        }
        if let Some(v) = it.value {
            work.push(*v);
        }
    }
}

fn drain(mut work: Vec<Node<'_>>) {
    while let Some(n) = work.pop() {
        match n {
            Node::BlockMap(mut c) | Node::BlockSeq(mut c) => {
                take_children(std::mem::take(&mut c.items), &mut work);
            }
            Node::Flow(mut f) => take_children(std::mem::take(&mut f.items), &mut work),
            Node::Document(mut d) => {
                if let Some(v) = d.value.take() {
                    work.push(*v);
                }
            }
            _ => {}
        }
    }
}

impl Drop for Collection<'_> {
    fn drop(&mut self) {
        if self.items.is_empty() {
            return;
        }
        let mut work = Vec::new();
        take_children(std::mem::take(&mut self.items), &mut work);
        drain(work);
    }
}

impl Drop for FlowCollection<'_> {
    fn drop(&mut self) {
        if self.items.is_empty() {
            return;
        }
        let mut work = Vec::new();
        take_children(std::mem::take(&mut self.items), &mut work);
        drain(work);
    }
}

impl Drop for Document<'_> {
    fn drop(&mut self) {
        if let Some(v) = self.value.take() {
            drain(vec![*v]);
        }
    }
}
