use oxyaml_syntax::JsString;

/// `ParseOptions` in yaml-unist-parser's `types.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseOptions {
    pub unique_keys: bool,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self { unique_keys: true }
    }
}

/// A point in yaml-unist-parser's `types.ts`. Lines and columns are one-based; offsets are zero-based.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub line: usize,
    pub column: usize,
    /// JavaScript string offset, in UTF-16 code units.
    pub offset: usize,
    /// Byte offset for slicing the printer's source.
    pub byte: usize,
}

/// `Position` in yaml-unist-parser's `types.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Position {
    pub start: Point,
    pub end: Point,
}

/// The identity of a `YamlUnistNode` from yaml-unist-parser's `types.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId(pub(super) usize);

/// The arena for yaml-unist-parser's tree (`types.ts`). Comment slots share the nodes in root.comments.
#[derive(Debug)]
pub struct Ast {
    pub root: NodeId,
    pub(super) nodes: Vec<Node>,
}

impl Ast {
    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.0)
    }

    pub fn get_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.get_mut(id.0)
    }
}

/// Common `Node`, `Parent` and comment attachment fields from yaml-unist-parser's `types.ts`.
#[derive(Debug)]
pub struct Node {
    pub kind: NodeKind,
    pub position: Position,
    pub children: Vec<NodeId>,
    pub content: Option<Content>,
    pub leading_comments: Vec<NodeId>,
    pub indicator_comment: Option<NodeId>,
    pub trailing_comment: Option<NodeId>,
    pub end_comments: Vec<NodeId>,
    /// The non-enumerable `_parent` back-reference, assigned during attachment.
    pub parent: Option<NodeId>,
}

/// `Content` in yaml-unist-parser's `types.ts`.
#[derive(Debug, Default)]
pub struct Content {
    pub anchor: Option<NodeId>,
    pub tag: Option<NodeId>,
    pub middle_comments: Vec<NodeId>,
}

/// `BlockValue` in yaml-unist-parser's `types.ts`.
#[derive(Debug)]
pub struct BlockValue {
    pub chomping: Chomping,
    pub indent: Option<u8>,
    pub value: JsString,
}

/// `BlockValue.chomping` in yaml-unist-parser's `types.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chomping {
    Clip,
    Keep,
    Strip,
}

/// `YamlUnistNode` variants and their own data from yaml-unist-parser's `types.ts`.
#[derive(Debug)]
pub enum NodeKind {
    Comment(String),
    Tag(String),
    Anchor(Option<String>),
    Root {
        comments: Vec<NodeId>,
    },
    Document {
        directives_end_marker: bool,
        document_end_marker: bool,
    },
    DocumentHead,
    DocumentBody,
    Directive {
        name: String,
        parameters: Vec<String>,
    },
    Alias(String),
    BlockLiteral(BlockValue),
    BlockFolded(BlockValue),
    Plain(JsString),
    QuoteSingle(JsString),
    QuoteDouble(JsString),
    Mapping,
    MappingItem,
    MappingKey,
    MappingValue,
    Sequence,
    SequenceItem,
    FlowMapping,
    FlowMappingItem,
    FlowSequence,
    FlowSequenceItem,
}

impl NodeKind {
    /// `Node.type` from yaml-unist-parser's `types.ts`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Comment(_) => "comment",
            Self::Tag(_) => "tag",
            Self::Anchor(_) => "anchor",
            Self::Root { .. } => "root",
            Self::Document { .. } => "document",
            Self::DocumentHead => "documentHead",
            Self::DocumentBody => "documentBody",
            Self::Directive { .. } => "directive",
            Self::Alias(_) => "alias",
            Self::BlockLiteral(_) => "blockLiteral",
            Self::BlockFolded(_) => "blockFolded",
            Self::Plain(_) => "plain",
            Self::QuoteSingle(_) => "quoteSingle",
            Self::QuoteDouble(_) => "quoteDouble",
            Self::Mapping => "mapping",
            Self::MappingItem => "mappingItem",
            Self::MappingKey => "mappingKey",
            Self::MappingValue => "mappingValue",
            Self::Sequence => "sequence",
            Self::SequenceItem => "sequenceItem",
            Self::FlowMapping => "flowMapping",
            Self::FlowMappingItem => "flowMappingItem",
            Self::FlowSequence => "flowSequence",
            Self::FlowSequenceItem => "flowSequenceItem",
        }
    }

    /// The `Parent` interface from yaml-unist-parser's `types.ts`.
    pub fn is_parent(&self) -> bool {
        matches!(
            self,
            Self::Root { .. }
                | Self::Document { .. }
                | Self::DocumentHead
                | Self::DocumentBody
                | Self::Mapping
                | Self::MappingItem
                | Self::MappingKey
                | Self::MappingValue
                | Self::Sequence
                | Self::SequenceItem
                | Self::FlowMapping
                | Self::FlowMappingItem
                | Self::FlowSequence
                | Self::FlowSequenceItem
        )
    }

    /// The `LeadingCommentAttachable` interface from yaml-unist-parser's `types.ts`.
    pub fn has_leading_comments(&self) -> bool {
        matches!(
            self,
            Self::Directive { .. }
                | Self::Alias(_)
                | Self::BlockLiteral(_)
                | Self::BlockFolded(_)
                | Self::Plain(_)
                | Self::QuoteSingle(_)
                | Self::QuoteDouble(_)
                | Self::Mapping
                | Self::MappingItem
                | Self::MappingValue
                | Self::Sequence
                | Self::SequenceItem
                | Self::FlowMapping
                | Self::FlowMappingItem
                | Self::FlowSequence
        )
    }

    /// The `TrailingCommentAttachable` interface from yaml-unist-parser's `types.ts`.
    pub fn has_trailing_comment(&self) -> bool {
        matches!(
            self,
            Self::Document { .. }
                | Self::DocumentHead
                | Self::Directive { .. }
                | Self::Alias(_)
                | Self::Plain(_)
                | Self::QuoteSingle(_)
                | Self::QuoteDouble(_)
                | Self::MappingKey
                | Self::MappingValue
                | Self::SequenceItem
                | Self::FlowMapping
                | Self::FlowSequence
        )
    }

    /// The `EndCommentAttachable` interface from yaml-unist-parser's `types.ts`.
    pub fn has_end_comments(&self) -> bool {
        matches!(
            self,
            Self::DocumentHead
                | Self::DocumentBody
                | Self::MappingKey
                | Self::MappingValue
                | Self::Sequence
                | Self::SequenceItem
                | Self::FlowMapping
                | Self::FlowSequence
        )
    }
}
