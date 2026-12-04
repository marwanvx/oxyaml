//! Syntax diagnostics: yls's `doValidation` (`services/yamlValidation.js`) without the schema part, followed by what
//! the validation handler does with its result (`languageserver/handlers/validationHandlers.js`).
//!
//! Order matters and is yls's: per document its errors, warnings, schema problems and extra validators; then
//! merge and dedup, then the `# yaml-language-server-disable` filter, then (handler) warning to error and removal of
//! equal diagnostics.

mod anchors;
mod cache;
mod filter;
mod merge;
mod positions;
mod schema;
pub(crate) mod style;

use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt;

use oxyaml_syntax::{
    ErrorCode, LineCol, ParseOptions, ParsedFile, YamlDocument, YamlError, is_js_space, parse_with,
};

pub use crate::doc_text::{Document, Range};
pub use cache::ValidationCache;
pub use oxyaml_settings::FlowStyle;
use positions::Positions;
pub use schema::{FileSchemas, SchemaInput};
pub use style::StyleOptions;

/// The JS exception a validator throws; `doValidation`'s catch swallows it.
pub(super) struct Thrown;

/// `MATCHES_MULTIPLE` of `yamlValidation.js`, dropped for Kubernetes files.
const MATCHES_MULTIPLE: &str = "Matches multiple schemas when only one must validate.";

/// `YAML_SOURCE` (`baseValidator.js`).
pub const SOURCE: &str = "YAML";

/// `DiagnosticSeverity`; the numbers are the LSP's.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Severity {
    Error = 1,
    Warning = 2,
    Information = 3,
    Hint = 4,
}

/// `DiagnosticTag`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Tag {
    Unnecessary = 1,
}

/// LSP `Diagnostic.code`: numeric (`ErrorCode`, e.g. `0` or schema codes) or string (`"flowMap"`, `"flowSeq"`,
/// `"mapKeyOrder"`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DiagnosticCode {
    Number(u32),
    String(&'static str),
}

impl DiagnosticCode {
    /// Numeric value when this code is an integer.
    #[must_use]
    pub const fn as_u32(self) -> Option<u32> {
        match self {
            Self::Number(n) => Some(n),
            Self::String(_) => None,
        }
    }
}

impl fmt::Display for DiagnosticCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(n) => write!(f, "{n}"),
            Self::String(s) => f.write_str(s),
        }
    }
}

/// An LSP `Diagnostic` with positions in the negotiated encoding.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Diagnostic {
    pub range: Range,
    pub message: String,
    pub severity: Severity,
    pub code: DiagnosticCode,
    pub source: Cow<'static, str>,
    pub tags: Vec<Tag>,
    /// `relatedInformation` of a schema problem (`toDiagnostic` in `yamlSchemaService.js`).
    pub related: Option<Related>,
    /// `data` of a schema problem: `{ schemaUri, values | properties }`.
    pub data: Option<serde_json::Value>,
}

/// One `relatedInformation` entry: a location at the start of `uri` and a message.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Related {
    pub uri: String,
    pub message: String,
}

/// What the language server publishes for a document: `doValidation` and then the handler's tail.
#[must_use]
pub fn diagnostics(
    document: Document<'_>,
    options: &ParseOptions,
    file: &ParsedFile,
    schemas: &FileSchemas<'_>,
    style: StyleOptions,
) -> Vec<Diagnostic> {
    finish(do_validation(document, options, file, schemas, style))
}

/// Publishes diagnostics while reusing schema problems from a prior version with the same settings.
#[must_use]
pub fn diagnostics_cached(
    document: Document<'_>,
    options: &ParseOptions,
    file: &ParsedFile,
    schemas: &FileSchemas<'_>,
    style: StyleOptions,
    previous: Option<&ValidationCache>,
) -> (Vec<Diagnostic>, ValidationCache) {
    let mut cache = cache::Revision::new(document, style, previous);
    let diagnostics = collect(document, options, file, schemas, style, Some(&mut cache));
    (finish(diagnostics), cache.next)
}

fn finish(mut diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
    // handler: "Convert all warnings to errors"
    for diagnostic in &mut diagnostics {
        if diagnostic.severity == Severity::Warning {
            diagnostic.severity = Severity::Error;
        }
    }
    remove_duplicates(diagnostics)
}

/// `YAMLValidation.doValidation` with `validationEnabled` true; `schemas` is what `getSchemaForResource` found for each
/// document. `file` is `document.text` parsed with
/// `options` (the caller caches it); a whitespace-only text is parsed here instead.
#[must_use]
pub fn do_validation(
    document: Document<'_>,
    options: &ParseOptions,
    file: &ParsedFile,
    schemas: &FileSchemas<'_>,
    style: StyleOptions,
) -> Vec<Diagnostic> {
    collect(document, options, file, schemas, style, None)
}

fn collect(
    document: Document<'_>,
    options: &ParseOptions,
    file: &ParsedFile,
    schemas: &FileSchemas<'_>,
    style: StyleOptions,
    mut cache: Option<&mut cache::Revision<'_>>,
) -> Vec<Diagnostic> {
    // `yamlDocumentsCache.getYamlDocument(textDocument, options, true)`: text with only whitespace is wrapped in `{}`
    // "to force schema selection". Offsets then refer to the wrapped text, positions to the document (see `Positions`).
    let whitespace_only = document.text.chars().all(is_js_space);
    let is_wrapped = whitespace_only
        && file
            .documents
            .first()
            .is_some_and(|doc| doc.contents.is_some());
    if whitespace_only {
        cache = None;
    }
    let parsed: Cow<'_, str> = if whitespace_only && !is_wrapped {
        Cow::Owned(format!("{{{}}}", document.text))
    } else {
        Cow::Borrowed(document.text)
    };
    let wrapped;
    let file = if matches!(parsed, Cow::Owned(_)) {
        wrapped = parse_with(&parsed, options, Some(document.text));
        &wrapped
    } else {
        file
    };

    // yls's `parse()` throws here (stack overflow); `doValidation` catches it and nothing was collected yet.
    // oxyaml_syntax reports the same inputs as a RESOURCE_EXHAUSTION error or a cut alias conversion.
    let thrown = file.documents.iter().any(|d| {
        d.ast.levels_exceeded()
            || d.errors
                .iter()
                .chain(&d.warnings)
                .any(|e| e.code == ErrorCode::ResourceExhaustion)
    });
    if thrown {
        return Vec::new();
    }

    let positions = Positions::new(document, &parsed);
    let mut collected = Vec::new();
    let mut schema_validators = schema::Validators::default();
    let mut ahead = schema::Ahead::new(
        &file.documents,
        &schemas.documents,
        cache.as_ref().is_none_or(|cache| cache.is_fresh()),
    );
    // `suppressKubernetesMatchesMultiple`
    let mut suppress_matches_multiple = schemas.kubernetes;
    for (index, yaml_document) in file.documents.iter().enumerate() {
        let input = schemas.documents.get(index).and_then(Option::as_ref);
        suppress_matches_multiple |= input.is_some_and(|input| input.is_kubernetes);
        // `getSchemaForResource` rejected or an additional validator threw: yls's `doValidation` catches it before
        // pushing anything for this document, so this document and the ones after it are lost while earlier ones stay.
        let schema_diagnostics = match input {
            Some(input) => {
                match input.diagnostics(
                    yaml_document,
                    index,
                    schema_validators.of(input, index),
                    &positions,
                    cache.as_deref_mut(),
                    &mut ahead,
                ) {
                    Some(found) => found,
                    None => break,
                }
            }
            None => Vec::new(),
        };
        let checks = match cache.as_deref_mut() {
            Some(cache) => cache.checks(yaml_document, style, &parsed, &positions),
            None => local_checks(yaml_document, style, &parsed, &positions),
        };
        let Ok(checks) = checks else {
            break;
        };
        collected.extend(
            yaml_document
                .errors
                .iter()
                .chain(&yaml_document.warnings)
                .map(|error| composer_diagnostic(error, &positions)),
        );
        collected.extend(schema_diagnostics);
        collected.extend(checks);
    }

    if suppress_matches_multiple {
        collected.retain(|d| d.message != MATCHES_MULTIPLE);
    }
    let merged = merge::merge_and_dedup(collected);
    filter::filter_suppressed(merged, &positions)
}

fn local_checks(
    doc: &YamlDocument,
    style: StyleOptions,
    text: &str,
    positions: &Positions<'_>,
) -> Result<Vec<Diagnostic>, Thrown> {
    let mut checks = style::validate_style(doc, style, positions)?;
    checks.extend(style::validate_key_order(doc, style, text, positions)?);
    checks.extend(anchors::validate(doc, text, positions)?);
    Ok(checks)
}

/// `yamlDiagToLSDiag` for a composer error or warning (`YAMLErrorToYamlDocDiagnostics`: severity error, range to the
/// end of the line of the start).
fn composer_diagnostic(error: &YamlError, positions: &Positions<'_>) -> Diagnostic {
    let start = positions.position_at(usize::from(error.range.start()));
    Diagnostic {
        range: Range {
            start,
            end: LineCol {
                line: start.line,
                col: positions.text().line_length(start.line),
            },
        },
        message: error.message.clone(),
        severity: Severity::Error,
        code: DiagnosticCode::Number(0),
        source: SOURCE.into(),
        tags: Vec::new(),
        related: None,
        data: None,
    }
}

/// `removeDuplicatesObj`: drops a diagnostic equal to an earlier one (yls compares their JSON).
fn remove_duplicates(mut diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let mut seen = HashSet::new();
    let mut keep = diagnostics
        .iter()
        .map(|d| {
            seen.insert((
                (
                    d.range.start.line,
                    d.range.start.col,
                    d.range.end.line,
                    d.range.end.col,
                ),
                d.message.as_str(),
                d.severity,
                d.code,
                d.tags.as_slice(),
                d.source.as_ref(),
                // JSON.stringify of the rest: `Debug` text is equal exactly when the values are.
                format!("{:?} {:?}", d.related, d.data),
            ))
        })
        .collect::<Vec<_>>()
        .into_iter();
    diagnostics.retain(|_| keep.next().unwrap_or(true));
    diagnostics
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxyaml_syntax::{ColumnUnit, LineIndex};

    fn run(text: &str) -> Vec<Diagnostic> {
        let index = LineIndex::new(text);
        let file = parse_with(text, &ParseOptions::default(), Some(text));
        diagnostics(
            Document {
                text,
                line_index: &index,
                unit: ColumnUnit::Utf16,
            },
            &ParseOptions::default(),
            &file,
            &FileSchemas::default(),
            StyleOptions::default(),
        )
    }

    fn show(diagnostics: &[Diagnostic]) -> Vec<String> {
        diagnostics
            .iter()
            .map(|d| {
                format!(
                    "{}:{}-{}:{} {:?} {}",
                    d.range.start.line,
                    d.range.start.col,
                    d.range.end.line,
                    d.range.end.col,
                    d.severity,
                    d.message
                )
            })
            .collect()
    }

    #[test]
    fn clean_file_has_no_diagnostics() {
        assert_eq!(show(&run("a: 1\nb: [x, y]\n")), Vec::<String>::new());
        assert_eq!(show(&run("")), Vec::<String>::new());
        assert_eq!(show(&run("  \n  \n")), Vec::<String>::new());
    }

    #[test]
    fn error_range_runs_to_the_end_of_the_line_including_its_break() {
        // yls's TextBuffer.getLineLength counts the line break: "a: 1\n" is 5 long
        let got = run("a: 1\na: 2\n");
        assert_eq!(show(&got), ["1:0-1:5 Error Map keys must be unique"]);
        // last line without a break
        let got = run("a: 1\na: 2");
        assert_eq!(show(&got), ["1:0-1:4 Error Map keys must be unique"]);
    }

    #[test]
    fn unused_anchor_is_an_information_with_the_unnecessary_tag() {
        let got = run("a: &x 1\n");
        assert_eq!(show(&got), ["0:3-0:5 Information Unused anchor \"&x\""]);
        assert_eq!(got[0].tags, [Tag::Unnecessary]);
        assert_eq!(got[0].source, SOURCE);
    }

    #[test]
    fn disable_comment_drops_the_diagnostic_of_the_next_line() {
        let got = run("a: 1\n# yaml-language-server-disable\na: 2\n");
        assert!(got.is_empty(), "{got:?}");
    }

    #[test]
    fn wrapped_whitespace_only_text_is_clean() {
        // the text is parsed as "{ \n}", an empty flow map
        assert_eq!(show(&run(" \n")), Vec::<String>::new());
    }
}
