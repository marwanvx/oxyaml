//! Syntax diagnostics: yls's `doValidation` (`services/yamlValidation.js`) without the schema part, followed by what
//! the validation handler does with its result (`languageserver/handlers/validationHandlers.js`).
//!
//! Order matters and is yls's: per document its errors, warnings, schema problems and extra validators; then
//! merge and dedup, then the `# yaml-language-server-disable` filter, then (handler) warning to error and removal of
//! equal diagnostics.

mod anchors;
mod filter;
mod merge;
mod messages;
mod positions;

use std::borrow::Cow;
use std::collections::HashSet;

use oxyaml_syntax::{
    ColumnUnit, ErrorCode, LineCol, LineIndex, ParseOptions, ParsedFile, YamlError, is_js_space,
    parse_with,
};

use positions::Positions;

/// `YAML_SOURCE` (`baseValidator.js`).
pub const SOURCE: &str = "YAML";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Range {
    pub start: LineCol,
    pub end: LineCol,
}

/// `DiagnosticSeverity`; the numbers are the LSP's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Severity {
    Error = 1,
    Warning = 2,
    Information = 3,
    Hint = 4,
}

/// `DiagnosticTag`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tag {
    Unnecessary = 1,
}

/// An LSP `Diagnostic` with positions in the negotiated encoding.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Diagnostic {
    pub range: Range,
    pub message: String,
    pub severity: Severity,
    /// `ErrorCode.Undefined` (0) for everything this crate produces.
    pub code: u32,
    pub source: &'static str,
    pub tags: Vec<Tag>,
}

/// One open document as the diagnostics see it.
#[derive(Clone, Copy, Debug)]
pub struct Document<'a> {
    pub text: &'a str,
    pub line_index: &'a LineIndex,
    pub unit: ColumnUnit,
}

/// What the language server publishes for a document: `doValidation` and then the handler's tail.
#[must_use]
pub fn diagnostics(
    document: Document<'_>,
    options: &ParseOptions,
    file: &ParsedFile,
) -> Vec<Diagnostic> {
    let mut diagnostics = do_validation(document, options, file);
    // handler: "Convert all warnings to errors"
    for diagnostic in &mut diagnostics {
        if diagnostic.severity == Severity::Warning {
            diagnostic.severity = Severity::Error;
        }
    }
    remove_duplicates(diagnostics)
}

/// `YAMLValidation.doValidation` with `validationEnabled` true and no schema. `file` is `document.text` parsed with `options` (the caller caches it); a whitespace-only text is parsed here instead.
#[must_use]
pub fn do_validation(
    document: Document<'_>,
    options: &ParseOptions,
    file: &ParsedFile,
) -> Vec<Diagnostic> {
    // `yamlDocumentsCache.getYamlDocument(textDocument, options, true)`: text with only whitespace is wrapped in `{}`
    // "to force schema selection". Offsets then refer to the wrapped text, positions to the document (see `Positions`).
    let parsed: Cow<'_, str> = if document.text.chars().all(is_js_space) {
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
    for yaml_document in &file.documents {
        // The validators run before anything of this document is pushed: a throw loses this document and the
        // ones after it, but keeps the earlier ones.
        let Ok(validators) = anchors::validate(yaml_document, &parsed, &positions) else {
            break;
        };
        collected.extend(
            yaml_document
                .errors
                .iter()
                .chain(&yaml_document.warnings)
                .map(|error| composer_diagnostic(error, &positions)),
        );
        // M2 seam: `getSchemaDiagnostics` (schema problems) goes here.
        // M2 seam: the style (`yaml.style.*`) and key-order (`yaml.keyOrdering`) validators go here, before the
        // unused-anchors validator, which yls always adds last.
        collected.extend(validators);
    }

    let merged = merge::merge_and_dedup(collected);
    filter::filter_suppressed(merged, &positions)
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
                col: positions.line_length(start.line),
            },
        },
        message: error.message.clone(),
        severity: Severity::Error,
        code: 0,
        source: SOURCE,
        tags: Vec::new(),
    }
}

/// `removeDuplicatesObj`: drops a diagnostic equal to an earlier one (yls compares their JSON).
fn remove_duplicates(diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let mut seen = HashSet::new();
    diagnostics
        .into_iter()
        .filter(|d| {
            seen.insert((
                (
                    d.range.start.line,
                    d.range.start.col,
                    d.range.end.line,
                    d.range.end.col,
                ),
                d.message.clone(),
                d.severity as u8,
                d.code,
                d.tags.iter().map(|t| *t as u8).collect::<Vec<_>>(),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
