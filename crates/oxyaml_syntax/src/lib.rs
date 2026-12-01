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
mod fx_hash;
mod js;
mod line_index;
pub mod nodes;
pub mod schema;

pub use ast::{Ast, AstId, AstKind, AstNode, KeyPath, PathSegment, Source, SourceId};
pub use compose::MAX_DEPTH;
pub use doc::{Directives, Version, YamlDocument};
pub use errors::{ErrorCode, YamlError};
pub use js::{JsString, is_js_space, number_to_string, trim as js_trim};
pub use line_index::{ColumnUnit, LineCol, LineIndex};
pub use nodes::{
    Alias, Anchor, Map, Node, NodeKind, NodeRange, Pair, Scalar, ScalarStyle, ScalarValue, Seq,
};
pub use schema::{CustomReturnType, CustomTag, CustomTagKind};
pub use text_size::{TextRange, TextSize};

/// The options yls passes to the composer: `{ strict: false, version, keepSourceTokens: true, customTags }`.
/// `custom_tags` are yls's `yaml.customTags` setting; `!include` is always present on top of them.
#[derive(Clone, Debug)]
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

/// The documents of one file.
#[derive(Clone, PartialEq, Debug)]
pub struct ParsedFile {
    pub documents: Vec<YamlDocument>,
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
#[must_use]
pub fn parse_with(text: &str, options: &ParseOptions, document: Option<&str>) -> ParsedFile {
    // yls: `isLastLineEmpty ? new Parser() : new Parser(lineCounter.addNewLine)`
    let count_lines = !document.is_some_and(ast::is_last_line_empty);
    let mut composer = compose::Compose::new(text, options);
    let mut headers = doc::header_comments::HeaderComments::default();
    let line_starts = cst::parse_streaming(text, count_lines, |node, depth| {
        headers.push(&node);
        composer.push(&node, depth);
        cst::release(node, depth);
    });
    let mut documents = composer.finish(true, text.len());
    let mut headers = headers.finish().into_iter();
    for d in &mut documents {
        d.header_comments = headers.next().unwrap_or_default();
        d.ast = ast::convert_document(d, text, line_starts.as_deref());
    }
    ParsedFile { documents }
}
