//! The open documents: text, version and line index, shared with background tasks as `Arc`s.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use gen_lsp_types::{
    Position, Range, TextDocumentContentChangeEvent, TextDocumentContentChangePartial, Uri,
};
use indexmap::IndexMap;
use oxyaml_ide::code_actions::CodeActionState;
use oxyaml_ide::diagnostics::ValidationCache;
use oxyaml_syntax::{
    ColumnUnit, LineCol, LineIndex, ParseOptions, ParsedFile, parse_edited, parse_with,
};

use crate::cancel::{CancelToken, Generation};

static NEXT_DOCUMENT_ID: AtomicU64 = AtomicU64::new(1);

/// A parse, made once by the first caller.
#[derive(Debug, Default)]
struct ParseCell {
    value: OnceLock<Arc<ParsedFile>>,
    previous: Mutex<Option<PreviousParse>>,
}

#[derive(Debug)]
struct PreviousParse {
    value: Arc<ParsedFile>,
    text: Arc<String>,
    edit: std::ops::Range<usize>,
}

#[derive(Clone, Debug)]
struct ValidationVersion {
    document_id: u64,
    settings_generation: u64,
    cache: Arc<ValidationCache>,
}

/// One version of an open document. Immutable: an edit makes a new `Document`.
#[derive(Debug)]
pub(crate) struct Document {
    id: u64,
    text: Arc<String>,
    version: i32,
    language_id: String,
    line_index: LineIndex,
    /// Advanced by every edit, so work started for an older version sees its token cancelled.
    generation: Generation,
    /// One parse per options (yls's `yamlDocumentsCache`); at most two: diagnostics and structure differ only with custom tags.
    parses: Mutex<Vec<(ParseOptions, Arc<ParseCell>)>>,
    /// The `{text}`-wrapped parse cached by validation for whitespace-only documents when `customTags` is empty.
    validated_wrapped: OnceLock<Arc<ParsedFile>>,
    validation: Mutex<Option<ValidationVersion>>,
    pub(crate) code_actions: CodeActionState,
    /// Advanced by every diagnostics run, so a run superseded by a newer one for the same version is cancelled.
    diagnostics_run: Generation,
    /// Whether this document version has published diagnostics since the last open, edit, or revalidation.
    published: AtomicBool,
}

impl Document {
    pub(crate) fn new(text: String, version: i32, language_id: String) -> Self {
        let line_index = LineIndex::new(&text);
        Self {
            id: NEXT_DOCUMENT_ID.fetch_add(1, Ordering::Relaxed),
            text: Arc::new(text),
            version,
            language_id,
            line_index,
            generation: Generation::default(),
            parses: Mutex::default(),
            validated_wrapped: OnceLock::default(),
            validation: Mutex::default(),
            code_actions: CodeActionState::default(),
            diagnostics_run: Generation::default(),
            published: AtomicBool::new(false),
        }
    }

    /// The text parsed with `options`, shared by every request on this version. The parse runs outside the lock;
    /// a caller that comes while it runs waits for it instead of parsing again.
    pub(crate) fn parsed(&self, options: &ParseOptions) -> Arc<ParsedFile> {
        let cell = {
            let mut parses = self.parses.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((_, cell)) = parses.iter().find(|(o, _)| o == options) {
                Arc::clone(cell)
            } else {
                let cell = Arc::default();
                parses.push((options.clone(), Arc::clone(&cell)));
                cell
            }
        };
        Arc::clone(cell.value.get_or_init(|| {
            let previous = cell
                .previous
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            Arc::new(match previous {
                Some(previous) => parse_edited(
                    previous.value,
                    &previous.text,
                    &self.text,
                    options,
                    previous.edit,
                ),
                None => parse_with(&self.text, options, Some(&self.text)),
            })
        }))
    }

    /// Parses `{text}` for whitespace-only validation (`addRootObject = true`) and caches it for code actions.
    pub(crate) fn parsed_wrapped(&self, options: &ParseOptions) -> Arc<ParsedFile> {
        Arc::clone(self.validated_wrapped.get_or_init(|| {
            let wrapped = format!("{{{}}}", self.text);
            Arc::new(parse_with(&wrapped, options, Some(&self.text)))
        }))
    }

    pub(crate) fn validated_wrapped(&self) -> Option<Arc<ParsedFile>> {
        self.validated_wrapped.get().map(Arc::clone)
    }

    pub(crate) fn validation_cache(
        &self,
        settings_generation: u64,
    ) -> Option<Arc<ValidationCache>> {
        self.validation
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .filter(|version| version.settings_generation == settings_generation)
            .map(|version| Arc::clone(&version.cache))
    }

    pub(crate) fn save_validation(&self, settings_generation: u64, cache: ValidationCache) {
        let mut validation = self
            .validation
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if validation
            .as_ref()
            .is_none_or(|version| version.settings_generation <= settings_generation)
        {
            *validation = Some(ValidationVersion {
                document_id: self.id,
                settings_generation,
                cache: Arc::new(cache),
            });
        }
    }

    /// A token for a diagnostics run of this version, cancelled by the next run (a settings change revalidates the
    /// same version) or by the next edit.
    pub(crate) fn diagnostics_token(&self) -> CancelToken {
        self.diagnostics_run.advance();
        self.diagnostics_run.token()
    }

    pub(crate) const fn id(&self) -> u64 {
        self.id
    }

    pub(crate) fn mark_published(&self) -> bool {
        !self.published.swap(true, Ordering::AcqRel)
    }

    pub(crate) fn is_published(&self) -> bool {
        self.published.load(Ordering::Acquire)
    }

    pub(crate) fn reset_published(&self) {
        self.published.store(false, Ordering::Release);
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    pub(crate) const fn version(&self) -> i32 {
        self.version
    }

    pub(crate) fn language_id(&self) -> &str {
        &self.language_id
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

    /// Applies changes in order like `FullTextDocument.update` (`vscode-languageserver-textdocument/lib/esm/main.js`).
    pub(crate) fn updated(
        &self,
        changes: &[TextDocumentContentChangeEvent],
        version: i32,
        unit: ColumnUnit,
    ) -> Self {
        let (mut text, mut line_index, partials) = changes
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, change)| match change {
                TextDocumentContentChangeEvent::TextDocumentContentChangeWholeDocument(whole) => {
                    Some((
                        whole.text.clone(),
                        LineIndex::new(&whole.text),
                        &changes[i + 1..],
                    ))
                }
                TextDocumentContentChangeEvent::TextDocumentContentChangePartial(_) => None,
            })
            .unwrap_or_else(|| ((*self.text).clone(), self.line_index.clone(), changes));
        let mut parses = Vec::new();
        for change in partials {
            if let TextDocumentContentChangeEvent::TextDocumentContentChangePartial(partial) =
                change
            {
                let edit = apply_partial(&mut text, &mut line_index, partial, unit);
                if changes.len() == 1 {
                    parses = self.incremental_parses(edit);
                }
            }
        }
        self.generation.advance();
        let validation = self
            .validation
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .filter(|version| version.document_id == self.id)
            .cloned();
        Self {
            id: NEXT_DOCUMENT_ID.fetch_add(1, Ordering::Relaxed),
            text: Arc::new(text),
            version,
            language_id: self.language_id.clone(),
            line_index,
            generation: self.generation.clone(),
            parses: Mutex::new(parses),
            validated_wrapped: OnceLock::default(),
            validation: Mutex::new(validation),
            code_actions: CodeActionState::default(),
            diagnostics_run: Generation::default(),
            published: AtomicBool::new(false),
        }
    }

    fn incremental_parses(
        &self,
        edit: std::ops::Range<usize>,
    ) -> Vec<(ParseOptions, Arc<ParseCell>)> {
        self.parses
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter_map(|(options, cell)| {
                let value = cell.value.get().filter(|file| file.documents.len() > 1)?;
                Some((
                    options.clone(),
                    Arc::new(ParseCell {
                        value: OnceLock::new(),
                        previous: Mutex::new(Some(PreviousParse {
                            value: Arc::clone(value),
                            text: Arc::clone(&self.text),
                            edit: edit.clone(),
                        })),
                    }),
                ))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_is_shared_per_version_and_options() {
        let doc = Document::new("a: 1\n".to_owned(), 1, "yaml".to_owned());
        let options = ParseOptions::default();
        assert!(Arc::ptr_eq(&doc.parsed(&options), &doc.parsed(&options)));
        let edit = TextDocumentContentChangeEvent::TextDocumentContentChangeWholeDocument(
            gen_lsp_types::TextDocumentContentChangeWholeDocument {
                text: "b: 2\n".to_owned(),
            },
        );
        let next = doc.updated(&[edit], 2, ColumnUnit::Utf16);
        assert!(!Arc::ptr_eq(&doc.parsed(&options), &next.parsed(&options)));
    }

    #[test]
    fn ranged_changes_reuse_the_previous_parse_with_matching_options() {
        let doc = Document::new("a: 1\n---\nb: 🌿2 end".to_owned(), 1, "yaml".to_owned());
        let options = ParseOptions::default();
        let before = doc.parsed(&options);
        let edit = TextDocumentContentChangeEvent::TextDocumentContentChangePartial(
            TextDocumentContentChangePartial::new(
                Range {
                    start: Position {
                        line: 2,
                        character: 5,
                    },
                    end: Position {
                        line: 2,
                        character: 6,
                    },
                },
                None,
                "42".to_owned(),
            ),
        );
        let next = doc.updated(&[edit], 2, ColumnUnit::Utf16);
        let after = next.parsed(&options);
        assert_eq!(next.text(), "a: 1\n---\nb: 🌿42 end");
        assert!(Arc::ptr_eq(&before.documents[0], &after.documents[0]));
        assert_eq!(*after, parse_with(next.text(), &options, Some(next.text())));
        let yaml11 = ParseOptions {
            version: oxyaml_syntax::Version::V1_1,
            ..options
        };
        assert!(!Arc::ptr_eq(
            &before.documents[0],
            &next.parsed(&yaml11).documents[0]
        ));
    }

    #[test]
    fn concurrent_callers_share_one_parse() {
        let doc = Document::new("a: 1\n".repeat(20_000), 1, "yaml".to_owned());
        let options = ParseOptions::default();
        let (a, b) = std::thread::scope(|s| {
            let a = s.spawn(|| doc.parsed(&options));
            let b = s.spawn(|| doc.parsed(&options));
            (a.join().unwrap(), b.join().unwrap())
        });
        assert!(Arc::ptr_eq(&a, &b));
    }

    #[test]
    fn a_new_diagnostics_run_cancels_the_previous_one() {
        let doc = Document::new("a: 1\n".to_owned(), 1, "yaml".to_owned());
        let first = doc.diagnostics_token();
        let second = doc.diagnostics_token();
        assert!(first.is_cancelled());
        assert!(!second.is_cancelled());
    }
}

fn apply_partial(
    text: &mut String,
    index: &mut LineIndex,
    change: &TextDocumentContentChangePartial,
    unit: ColumnUnit,
) -> std::ops::Range<usize> {
    // `getWellformedRange`: a reversed range is read the other way round.
    let Range { start, end } = change.range;
    let (start, end) = if (start.line, start.character) > (end.line, end.character) {
        (end, start)
    } else {
        (start, end)
    };
    let start = usize::from(index.offset(text, line_col(start), unit));
    let end = usize::from(index.offset(text, line_col(end), unit));
    let range = start.min(end)..end.max(start);
    index.replace(text, range.clone(), &change.text);
    range
}

const fn line_col(position: Position) -> LineCol {
    LineCol {
        line: position.line,
        col: position.character,
    }
}

/// The open documents of a session, in open order (matching JS `Map`). Cloning is cheap (one `Arc`);
/// an edit copies the map only while a background snapshot still holds the old one.
#[derive(Debug, Clone, Default)]
pub(crate) struct Documents {
    by_uri: Arc<IndexMap<Uri, Arc<Document>>>,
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
        Arc::make_mut(&mut self.by_uri).shift_remove(uri)
    }
}
