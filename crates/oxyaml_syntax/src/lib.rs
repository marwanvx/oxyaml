//! YAML parsing: lossless tree with byte ranges, multi-document, YAML 1.1/1.2, custom tags; the `cst` module ports the
//! eemeli/yaml lexer and CST parser, `compose` its composer; `LineIndex` for line/column and UTF-16 conversion.
//!
//! `parse` is yaml-language-server's `parse()` (`parser/yamlParser07.js`): the eemeli/yaml 2.8.3 parser and
//! composer with `strict: false`, `keepSourceTokens: true` and yls's tag list. Everything it returns is owned.

pub mod ast;
mod compose;
pub mod cst;
pub mod doc;
pub mod errors;
mod incremental;
mod js;
mod line_index;
pub mod nodes;
pub mod schema;

pub use ast::{Ast, AstId, AstKind, AstNode, KeyPath, PathSegment, Source, SourceId};
pub use compose::{MAX_DEPTH, with_composed_cst};
pub use doc::{Directives, Version, YamlDocument};
pub use errors::{ErrorCode, YamlError};
pub use incremental::parse_edited;
pub use js::{
    JsString, JsValue, decode_uri_component, is_js_space, json_stringify, number_to_string,
    percent_decode, trim as js_trim,
};
pub use line_index::{ColumnUnit, LineCol, LineIndex};
pub use nodes::{
    Alias, Anchor, FlowToken, Map, Node, NodeKind, NodeRange, Pair, Scalar, ScalarStyle,
    ScalarValue, Seq,
};
pub use schema::{CustomReturnType, CustomTag, CustomTagKind};
use std::sync::Arc;
pub use text_size::{TextRange, TextSize};

/// The options yls passes to the composer: `{ strict: false, version, keepSourceTokens: true, customTags }`.
/// `custom_tags` are yls's `yaml.customTags` setting; `!include` is always present on top of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseOptions {
    pub version: Version,
    pub custom_tags: Vec<CustomTag>,
}

impl ParseOptions {
    /// Options from the raw `yaml.yamlVersion` and `yaml.customTags` settings; invalid custom tags are ignored as in yls.
    #[must_use]
    pub fn from_settings<S: AsRef<str>>(version: Version, custom_tags: &[S]) -> Self {
        ParseOptions {
            version,
            custom_tags: CustomTag::from_settings(custom_tags),
        }
    }
}

impl Default for ParseOptions {
    /// yls's `defaultOptions`: YAML 1.2, no custom tags.
    fn default() -> Self {
        ParseOptions {
            version: Version::V1_2,
            custom_tags: Vec::new(),
        }
    }
}

/// eemeli/yaml composer options for consumers of the source-token tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComposerOptions {
    pub strict: bool,
    pub unique_keys: bool,
    /// `None` follows the document version (enabled in YAML 1.1).
    pub merge: Option<bool>,
}

impl Default for ComposerOptions {
    fn default() -> Self {
        Self {
            strict: true,
            unique_keys: true,
            merge: None,
        }
    }
}

/// The documents of one file.
#[derive(Clone, PartialEq, Debug)]
pub struct ParsedFile {
    pub documents: Vec<Arc<YamlDocument>>,
}

/// Parses and composes `text`: `new Composer(options).compose(new Parser().parse(text), true, text.length)`.
/// Never panics; nesting deeper than [`MAX_DEPTH`] collections gets a `RESOURCE_EXHAUSTION` error on the document.
#[must_use]
pub fn parse(text: &str, options: &ParseOptions) -> ParsedFile {
    parse_with(text, options, None)
}

/// yls's `parse(text, options, document)`: [`parse`] plus the conversion of every document to its [`Ast`], which yls does
/// when it sets `SingleYAMLDocument.internalDocument`. `document` is the text of the open document (`text` itself, or
/// the whitespace-only original when the caller wrapped it in `{}`); when its last line is empty or blank yls's parser
/// gets no line counter and the AST keeps the trailing line break in the lengths of multi-line nodes.
/// Documents from which `parse_with` converts their trees on several threads.
const PARALLEL_DOCUMENTS: usize = 64;

#[must_use]
pub fn parse_with(text: &str, options: &ParseOptions, document: Option<&str>) -> ParsedFile {
    // yls: `isLastLineEmpty ? new Parser() : new Parser(lineCounter.addNewLine)`
    let count_lines = !document.is_some_and(ast::is_last_line_empty);
    parse_with_lines(text, options, count_lines)
}

fn parse_with_lines(text: &str, options: &ParseOptions, count_lines: bool) -> ParsedFile {
    // the CST (and its arena) is freed before the AST is built, so the two are never in memory together
    let (mut documents, line_starts, shallow) = {
        let bump = bumpalo::Bump::new();
        let (tokens, depth_bound) = cst::parse_with_depth(text, count_lines, &bump);
        let mut documents =
            compose::compose(text, count_lines, &tokens.tokens, depth_bound, options);
        let mut headers =
            doc::header_comments::document_header_comments(&tokens.tokens).into_iter();
        for d in &mut documents {
            d.header_comments = headers.next().unwrap_or_default();
        }
        let shallow = depth_bound.is_some_and(|depth| depth <= compose::INLINE_DEPTH);
        (documents, tokens.line_starts, shallow)
    };
    let lines = line_starts.as_deref();
    let convert = |documents: &mut [doc::YamlDocument]| {
        for d in documents {
            d.ast = ast::convert_document(d.contents.as_ref(), text, lines);
        }
    };
    // Converting is per document and about two thirds of the parse of a file with thousands of them. Shallow trees
    // only: a spawned thread has a small stack and a deep tree recurses.
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4);
    if shallow && threads > 1 && documents.len() >= PARALLEL_DOCUMENTS {
        let size = documents.len().div_ceil(threads);
        std::thread::scope(|scope| {
            for chunk in documents.chunks_mut(size) {
                scope.spawn(|| convert(chunk));
            }
        });
    } else {
        convert(&mut documents);
    }
    ParsedFile {
        documents: documents.into_iter().map(Arc::new).collect(),
    }
}

impl Ast {
    /// Update the converted tree after an IDE feature edits the composed contents.
    #[must_use]
    pub fn from_contents(contents: &Node, text: &str) -> Self {
        let line_starts = if ast::is_last_line_empty(text) {
            None
        } else {
            let bump = bumpalo::Bump::new();
            cst::parse(text, true, &bump).line_starts
        };
        ast::convert_document(Some(contents), text, line_starts.as_deref())
    }
}
