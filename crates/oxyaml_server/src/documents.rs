//! The open documents: text, version and line index, shared with background tasks as `Arc`s.

use std::collections::HashMap;
use std::sync::Arc;

use gen_lsp_types::{
    Position, Range, TextDocumentContentChangeEvent, TextDocumentContentChangePartial, Uri,
};
use oxyaml_syntax::{ColumnUnit, LineCol, LineIndex};

use crate::cancel::{CancelToken, Generation};

/// One version of an open document. Immutable: an edit makes a new `Document`.
#[derive(Debug)]
pub(crate) struct Document {
    text: String,
    version: i32,
    line_index: LineIndex,
    /// Advanced by every edit, so work started for an older version sees its token cancelled.
    generation: Generation,
}

impl Document {
    pub(crate) fn new(text: String, version: i32) -> Self {
        let line_index = LineIndex::new(&text);
        Self {
            text,
            version,
            line_index,
            generation: Generation::default(),
        }
    }

    #[cfg_attr(
        not(feature = "test-requests"),
        allow(
            dead_code,
            reason = "read by the features of M1; the test requests read it now"
        )
    )]
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    pub(crate) const fn version(&self) -> i32 {
        self.version
    }

    pub(crate) const fn line_index(&self) -> &LineIndex {
        &self.line_index
    }

    /// A token cancelled by the next edit or close of this document (diagnostics hold one).
    pub(crate) fn token(&self) -> CancelToken {
        self.generation.token()
    }

    /// Cancels every token issued from this document's generation.
    pub(crate) fn generation_advance(&self) {
        self.generation.advance();
    }

    /// The document after `changes`, applied in order like `TextDocument.update`. The new document
    /// shares this one's generation, which is advanced.
    pub(crate) fn updated(
        &self,
        changes: &[TextDocumentContentChangeEvent],
        version: i32,
        unit: ColumnUnit,
    ) -> Self {
        let mut text = self.text.clone();
        // `rebuilt` is the index of the current text once an edit has made `self.line_index` stale.
        let mut rebuilt: Option<LineIndex> = None;
        let mut edited = false;
        for change in changes {
            match change {
                TextDocumentContentChangeEvent::TextDocumentContentChangeWholeDocument(whole) => {
                    text.clone_from(&whole.text);
                    rebuilt = None;
                    edited = true;
                }
                TextDocumentContentChangeEvent::TextDocumentContentChangePartial(partial) => {
                    if edited && rebuilt.is_none() {
                        rebuilt = Some(LineIndex::new(&text));
                    }
                    let index = rebuilt.as_ref().unwrap_or(&self.line_index);
                    apply_partial(&mut text, index, partial, unit);
                    rebuilt = None;
                    edited = true;
                }
            }
        }
        self.generation.advance();
        let line_index = LineIndex::new(&text);
        Self {
            text,
            version,
            line_index,
            generation: self.generation.clone(),
        }
    }
}

fn apply_partial(
    text: &mut String,
    index: &LineIndex,
    change: &TextDocumentContentChangePartial,
    unit: ColumnUnit,
) {
    // `getWellformedRange`: a reversed range is read the other way round.
    let Range { start, end } = change.range;
    let (start, end) = if (start.line, start.character) > (end.line, end.character) {
        (end, start)
    } else {
        (start, end)
    };
    let start = usize::from(index.offset(text, line_col(start), unit));
    let end = usize::from(index.offset(text, line_col(end), unit));
    text.replace_range(start.min(end)..end.max(start), &change.text);
}

const fn line_col(position: Position) -> LineCol {
    LineCol {
        line: position.line,
        col: position.character,
    }
}

/// The open documents of a session. Cloning is cheap (one `Arc`); an edit copies the map only
/// while a background snapshot still holds the old one.
#[derive(Debug, Clone, Default)]
pub(crate) struct Documents {
    by_uri: Arc<HashMap<Uri, Arc<Document>>>,
}

impl Documents {
    pub(crate) fn get(&self, uri: &Uri) -> Option<&Arc<Document>> {
        self.by_uri.get(uri)
    }

    pub(crate) fn insert(&mut self, uri: Uri, document: Document) {
        Arc::make_mut(&mut self.by_uri).insert(uri, Arc::new(document));
    }

    pub(crate) fn uris(&self) -> Vec<Uri> {
        self.by_uri.keys().cloned().collect()
    }

    pub(crate) fn remove(&mut self, uri: &Uri) -> Option<Arc<Document>> {
        Arc::make_mut(&mut self.by_uri).remove(uri)
    }
}
