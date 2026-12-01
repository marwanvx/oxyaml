//! The composed document. Port of the parts of eemeli/yaml 2.8.3 `src/doc/Document.js` that the composer fills in
//! (`contents`, `errors`, `warnings`, `directives`, `range`, comments), without its JS API.

pub mod anchors;
mod directives;
pub(crate) mod header_comments;

pub use directives::{Directives, Version, YamlDirective};

use crate::errors::YamlError;
use crate::nodes::{Node, NodeRange};

/// A YAML document of a file (`Document`).
#[derive(Clone, PartialEq, Debug)]
pub struct YamlDocument {
    /// `None` only for the empty document yls forces when a file has no document at all (`contents: null`).
    pub contents: Option<Node>,
    pub errors: Vec<YamlError>,
    pub warnings: Vec<YamlError>,
    /// `%YAML` and `%TAG` directives, `---` and `...` markers.
    pub directives: Directives,
    /// `doc.range`: [start, end of contents, end of the document with its trailing comments and `...`].
    pub range: NodeRange,
    /// A comment after the document (`doc.comment`); never empty.
    pub comment: Option<String>,
    /// A comment before the document (`doc.commentBefore`); never empty.
    pub comment_before: Option<String>,
    /// `SingleYAMLDocument.documentHeaderComments`: the comment lines (with their `#`) above the document.
    pub header_comments: Vec<String>,
    /// The converted tree (`SingleYAMLDocument.root`), built by [`parse`](crate::parse) as yls's parser does; empty for a
    /// document the composer returned without it.
    pub ast: crate::ast::Ast,
}
