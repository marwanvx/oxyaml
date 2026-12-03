//! Port of eemeli/yaml 2.8.3 `src/errors.ts`: the error codes, plus every message text of the composer.
//! Messages are only ever built here; call sites pass the pieces. The texts must stay byte-equal to
//! the oracle's: the `doc` differential harness compares them.

use crate::js::json_stringify;
use text_size::TextRange;

/// `ErrorCode` of errors.ts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ErrorCode {
    AliasProps,
    BadAlias,
    BadDirective,
    BadDqEscape,
    BadIndent,
    BadPropOrder,
    BadScalarStart,
    BlockAsImplicitKey,
    BlockInFlow,
    DuplicateKey,
    Impossible,
    Key1024Chars,
    MissingChar,
    MultilineImplicitKey,
    MultipleAnchors,
    MultipleDocs,
    MultipleTags,
    NonStringKey,
    ResourceExhaustion,
    TabAsIndent,
    TagResolveFailed,
    UnexpectedToken,
    BadCollectionType,
}

impl ErrorCode {
    /// The upstream string, e.g. `BAD_DQ_ESCAPE`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::AliasProps => "ALIAS_PROPS",
            ErrorCode::BadAlias => "BAD_ALIAS",
            ErrorCode::BadDirective => "BAD_DIRECTIVE",
            ErrorCode::BadDqEscape => "BAD_DQ_ESCAPE",
            ErrorCode::BadIndent => "BAD_INDENT",
            ErrorCode::BadPropOrder => "BAD_PROP_ORDER",
            ErrorCode::BadScalarStart => "BAD_SCALAR_START",
            ErrorCode::BlockAsImplicitKey => "BLOCK_AS_IMPLICIT_KEY",
            ErrorCode::BlockInFlow => "BLOCK_IN_FLOW",
            ErrorCode::DuplicateKey => "DUPLICATE_KEY",
            ErrorCode::Impossible => "IMPOSSIBLE",
            ErrorCode::Key1024Chars => "KEY_OVER_1024_CHARS",
            ErrorCode::MissingChar => "MISSING_CHAR",
            ErrorCode::MultilineImplicitKey => "MULTILINE_IMPLICIT_KEY",
            ErrorCode::MultipleAnchors => "MULTIPLE_ANCHORS",
            ErrorCode::MultipleDocs => "MULTIPLE_DOCS",
            ErrorCode::MultipleTags => "MULTIPLE_TAGS",
            ErrorCode::NonStringKey => "NON_STRING_KEY",
            ErrorCode::ResourceExhaustion => "RESOURCE_EXHAUSTION",
            ErrorCode::TabAsIndent => "TAB_AS_INDENT",
            ErrorCode::TagResolveFailed => "TAG_RESOLVE_FAILED",
            ErrorCode::UnexpectedToken => "UNEXPECTED_TOKEN",
            ErrorCode::BadCollectionType => "BAD_COLLECTION_TYPE",
        }
    }
}

/// A `YAMLParseError` or `YAMLWarning` (which list it sits in tells them apart); `range` is `pos` in bytes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct YamlError {
    pub code: ErrorCode,
    pub message: String,
    pub range: TextRange,
}

// ---- compose/composer.js
pub(crate) const MISSING_DOC_START: &str = "Missing directives-end/doc-start indicator line";
pub(crate) const MISSING_DOC_START_AT_END: &str = "Missing directives-end indicator line";
pub(crate) const DOC_END_WITHOUT_DOC: &str = "Unexpected doc-end without preceding document";
/// An `error` CST token: `token.message`, plus the JSON of its source when it has one.
pub(crate) fn error_token(message: &str, source: &str) -> String {
    if source.is_empty() {
        message.to_owned()
    } else {
        format!("{message}: {}", json_stringify(source))
    }
}
pub(crate) fn unsupported_stream_token(ty: &str) -> String {
    format!("Unsupported token {ty}")
}

// ---- compose/compose-doc.js
pub(crate) const BLOCK_ON_DOC_START_LINE: &str =
    "Block collection cannot start on same line with directives-end marker";

// ---- compose/compose-node.js
pub(crate) const ALIAS_PROPS: &str = "An alias node must not specify any properties";
pub(crate) const EMPTY_ANCHOR: &str = "Anchor cannot be an empty string";
pub(crate) const EMPTY_ALIAS: &str = "Alias cannot be an empty string";
pub(crate) const ALIAS_ENDING_IN_COLON: &str = "Alias ending in : is ambiguous";
pub(crate) fn unsupported_token(ty: &str) -> String {
    format!("Unsupported token (type: {ty})")
}
/// The JS exception a stack overflow raises; the composer's catch turns it into a `RESOURCE_EXHAUSTION` error.
pub(crate) const STACK_OVERFLOW: &str = "Maximum call stack size exceeded";
/// V8's `RangeError` of `String.fromCodePoint`.
pub(crate) fn invalid_code_point(code: u64) -> String {
    format!("Invalid code point {code}")
}
/// V8's `TypeError` for reading a property of `undefined`.
pub(crate) fn undefined_property(prop: &str) -> String {
    format!("Cannot read properties of undefined (reading '{prop}')")
}

// ---- compose/compose-collection.js
pub(crate) const MISSING_NEWLINE_AFTER_SEQ_PROPS: &str =
    "Missing newline after block sequence props";
pub(crate) fn bad_collection_type(tag: &str, exp_type: &str, expects: &str) -> String {
    format!("{tag} used for {exp_type} collection, but expects {expects}")
}
pub(crate) fn unresolved_tag(tag_name: &str) -> String {
    format!("Unresolved tag: {tag_name}")
}

// ---- compose/compose-scalar.js
pub(crate) fn value_parsed_as_either(ts: &str, cs: &str) -> String {
    format!("Value may be parsed as either {ts} or {cs}")
}

// ---- compose/resolve-props.js
pub(crate) const PROPS_NEED_SPACE: &str =
    "Tags and anchors must be separated from the next token by white space";
/// eemeli/yaml `compose/resolve-props.ts`: tab in indentation.
pub const TAB_AS_INDENT: &str = "Tabs are not allowed as indentation";
pub(crate) const COMMENT_NEEDS_SPACE: &str =
    "Comments must be separated from other tokens by white space characters";
pub(crate) const MULTIPLE_ANCHORS: &str = "A node can have at most one anchor";
pub(crate) const ANCHOR_ENDING_IN_COLON: &str = "Anchor ending in : is ambiguous";
pub(crate) const MULTIPLE_TAGS: &str = "A node can have at most one tag";
pub(crate) fn props_after_indicator(indicator: &str) -> String {
    format!("Anchors and tags must be after the {indicator} indicator")
}
pub(crate) fn unexpected_in(indicator: &str, flow: Option<&str>) -> String {
    format!("Unexpected {indicator} in {}", flow.unwrap_or("collection"))
}
pub(crate) fn unexpected_comma_in(flow: &str) -> String {
    format!("Unexpected , in {flow}")
}
pub(crate) fn unexpected_token_kind(ty: &str) -> String {
    format!("Unexpected {ty} token")
}

// ---- compose/resolve-block-map.js
pub(crate) const START_COL: &str = "All mapping items must start at the same column";
pub(crate) const SEQ_AS_IMPLICIT_KEY: &str =
    "A block sequence may not be used as an implicit map key";
pub(crate) const IMPLICIT_KEY_ONE_LINE: &str = "Implicit keys need to be on a single line";
pub(crate) const DUPLICATE_KEY: &str = "Map keys must be unique";
pub(crate) const NESTED_COMPACT_MAP: &str = "Nested mappings are not allowed in compact mappings";
pub(crate) const BLOCK_KEY_OVER_1024: &str =
    "The : indicator must be at most 1024 chars after the start of an implicit block mapping key";
pub(crate) const KEY_WITHOUT_VALUE: &str = "Implicit map keys need to be followed by map values";
pub(crate) const MAP_COMMENT_TRAILING: &str = "Map comment with trailing content";

// ---- compose/resolve-block-seq.js
pub(crate) const SEQ_START_COL: &str = "All sequence items must start at the same column";
pub(crate) const SEQ_ITEM_WITHOUT_INDICATOR: &str = "Sequence item without - indicator";

// ---- compose/resolve-end.js
pub(crate) fn unexpected_at_node_end(ty: &str) -> String {
    format!("Unexpected {ty} at node end")
}

// ---- compose/resolve-flow-collection.js
pub(crate) const BLOCK_IN_FLOW: &str = "Block collections are not allowed within flow collections";
pub(crate) fn unexpected_empty_item(fc: &str) -> String {
    format!("Unexpected empty item in {fc}")
}
pub(crate) const FLOW_SEQ_KEY_ONE_LINE: &str =
    "Implicit keys of flow sequence pairs need to be on a single line";
pub(crate) fn missing_comma_between(fc: &str) -> String {
    format!("Missing , between {fc} items")
}
pub(crate) const FLOW_KEY_OVER_1024: &str =
    "The : indicator must be at most 1024 chars after the start of an implicit flow sequence key";
pub(crate) fn missing_space_after_colon(fc: &str) -> String {
    format!("Missing space after : in {fc}")
}
pub(crate) fn missing_comma_or_colon(fc: &str) -> String {
    format!("Missing , or : between {fc} items")
}
pub(crate) fn flow_must_end(name: &str, expected_end: char, at_root: bool) -> String {
    if at_root {
        format!("{name} must end with a {expected_end}")
    } else {
        format!(
            "{name} in block collection must be sufficiently indented and end with a {expected_end}"
        )
    }
}

// ---- compose/util-flow-indent-check.js
pub(crate) const FLOW_END_INDENT: &str = "Flow end indicator should be more indented than parent";

// ---- compose/resolve-block-scalar.js
pub(crate) const BLOCK_HEADER_NOT_FOUND: &str = "Block scalar header not found";
pub(crate) fn block_header_extra(source: &str) -> String {
    format!("Block scalar header includes extra characters: {source}")
}
pub(crate) fn block_header_token(ty: &str) -> String {
    format!("Unexpected token in block scalar header: {ty}")
}
pub(crate) const BLOCK_MORE_INDENTED_EMPTY: &str = "Block scalars with more-indented leading empty lines must use an explicit indentation indicator";
pub(crate) const BLOCK_IN_COLLECTION_INDENT: &str =
    "Block scalar values in collections must be indented";
pub(crate) fn block_less_indented(explicit: bool) -> String {
    let src = if explicit {
        "explicit indentation indicator"
    } else {
        "first line"
    };
    format!("Block scalar lines must not be less indented than their {src}")
}

// ---- compose/resolve-flow-scalar.js
pub(crate) fn expected_flow_scalar(ty: &str) -> String {
    format!("Expected a flow scalar value, but found: {ty}")
}
pub(crate) fn plain_bad_start(bad_char: &str) -> String {
    format!("Plain value cannot start with {bad_char}")
}
pub(crate) const MISSING_SINGLE_QUOTE: &str = "Missing closing 'quote";
pub(crate) const MISSING_DOUBLE_QUOTE: &str = "Missing closing \"quote";
pub(crate) fn invalid_escape(raw: &str) -> String {
    format!("Invalid escape sequence {raw}")
}

// ---- doc/directives.js
pub(crate) const TAG_DIRECTIVE_PARTS: &str = "%TAG directive should contain exactly two parts";
pub(crate) const YAML_DIRECTIVE_PARTS: &str = "%YAML directive should contain exactly one part";
pub(crate) fn unsupported_yaml_version(version: &str) -> String {
    format!("Unsupported YAML version {version}")
}
pub(crate) fn unknown_directive(name: &str) -> String {
    format!("Unknown directive {name}")
}
pub(crate) fn not_a_valid_tag(source: &str) -> String {
    format!("Not a valid tag: {source}")
}
pub(crate) fn verbatim_tag_invalid(source: &str) -> String {
    format!("Verbatim tags aren't resolved, so {source} is invalid.")
}
pub(crate) const VERBATIM_TAG_END: &str = "Verbatim tags must end with a >";
pub(crate) fn tag_without_suffix(source: &str) -> String {
    format!("The {source} tag has no suffix")
}
/// `String(error)` of the `URIError` that `decodeURIComponent` throws.
pub(crate) const URI_MALFORMED: &str = "URIError: URI malformed";
pub(crate) fn tag_handle_unresolved(source: &str) -> String {
    format!("Could not resolve tag: {source}")
}

// ---- doc/anchors.js
pub(crate) fn anchor_invalid(anchor: &str) -> String {
    format!(
        "Anchor must not contain whitespace or control characters: {}",
        json_stringify(anchor)
    )
}

// ---- schema/yaml11/pairs.js, omap.js, set.js
pub(crate) const PAIRS_OWN_INDICATOR: &str = "Each pair must have its own sequence indicator";
pub(crate) const EXPECTED_SEQ_FOR_TAG: &str = "Expected a sequence for this tag";
pub(crate) const EXPECTED_MAP_FOR_TAG: &str = "Expected a mapping for this tag";
pub(crate) const SET_NULL_VALUES: &str = "Set items must all have null values";
pub(crate) fn omap_duplicate_key(key: &str) -> String {
    format!("Ordered maps must not include duplicate keys: {key}")
}

// ---- parser.js (CST error tokens)
pub(crate) fn not_a_yaml_token(source: &str) -> String {
    format!("Not a YAML token: {source}")
}
pub(crate) const POP_EMPTY_STACK: &str = "Tried to pop an empty stack";
pub(crate) fn unexpected_token_in(ty: &str, place: &str) -> String {
    format!("Unexpected {ty} token in YAML {place}")
}
pub(crate) const SEQ_IND_SAME_LINE_AS_KEY: &str = "Unexpected block-seq-ind on same line with key";

// ---- yaml-language-server custom-tag-provider.js (IncludeTag)
pub(crate) const INCLUDE_WITHOUT_VALUE: &str = "!include without value";
