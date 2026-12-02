//! `utils/diagnostic-filter.js`: `# yaml-language-server-disable` comments.

use oxyaml_syntax::{is_js_space, js_trim};

use super::Diagnostic;
use super::positions::Positions;

const KEYWORD: &str = "yaml-language-server-disable";

/// `YAML_DISABLE_PATTERN` = `/^\s*#\s*yaml-language-server-disable\b(.*)$/` on one line without its break: the text
/// after the keyword. `.` does not match `\n`, `\r`, U+2028 and U+2029, so a line holding one of them (U+2028 or
/// U+2029; the others were stripped) does not match.
fn disable_specifiers_text(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches(is_js_space).strip_prefix('#')?;
    let rest = rest.trim_start_matches(is_js_space).strip_prefix(KEYWORD)?;
    // `\b` after a word character: the next character must not be one (\w = [A-Za-z0-9_])
    if rest
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return None;
    }
    if rest.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
        return None;
    }
    Some(rest)
}

/// `parseDisableSpecifiers`: lower-cased, trimmed, non-empty comma separated parts; empty means "everything".
fn parse_specifiers(raw: &str) -> Vec<String> {
    let trimmed = js_trim(raw);
    if trimmed.is_empty() {
        return Vec::new();
    }
    trimmed
        .split(',')
        .map(|s| js_trim(s).to_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

/// `shouldSuppressDiagnostic`.
fn should_suppress(specifiers: &[String], message: &str) -> bool {
    if specifiers.is_empty() {
        return true;
    }
    let lower = message.to_lowercase();
    specifiers.iter().any(|spec| lower.contains(spec.as_str()))
}

/// `filterSuppressedDiagnostics`: drops a diagnostic whose start line is directly preceded by a disable comment.
pub(super) fn filter_suppressed(
    diagnostics: Vec<Diagnostic>,
    positions: &Positions<'_>,
) -> Vec<Diagnostic> {
    filter_by_line(diagnostics, |line| positions.text().line_content(line))
}

fn filter_by_line<'a>(
    diagnostics: Vec<Diagnostic>,
    line_text: impl Fn(u32) -> Option<&'a str>,
) -> Vec<Diagnostic> {
    diagnostics
        .into_iter()
        .filter(|diagnostic| {
            let line = diagnostic.range.start.line;
            if line == 0 {
                return true;
            }
            let Some(previous) = line_text(line - 1) else {
                return true;
            };
            let Some(raw) = disable_specifiers_text(previous) else {
                return true;
            };
            !should_suppress(&parse_specifiers(raw), &diagnostic.message)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use oxyaml_syntax::LineCol;

    use super::super::{DiagnosticCode, Range, SOURCE, Severity};
    use super::*;

    fn diag_on(line: u32, message: &str) -> Diagnostic {
        let at = LineCol { line, col: 0 };
        Diagnostic {
            range: Range { start: at, end: at },
            message: message.to_owned(),
            severity: Severity::Error,
            code: DiagnosticCode::Number(0),
            source: SOURCE.into(),
            tags: Vec::new(),
            related: None,
            data: None,
        }
    }

    fn kept(lines: &[&str], diagnostics: Vec<Diagnostic>) -> usize {
        filter_by_line(diagnostics, |l| lines.get(l as usize).copied()).len()
    }

    #[test]
    fn bare_comment_suppresses_everything_on_the_next_line_only() {
        let lines = ["  #   yaml-language-server-disable", "x", "y"];
        assert_eq!(kept(&lines, vec![diag_on(1, "a"), diag_on(2, "b")]), 1);
    }

    #[test]
    fn specifiers_are_case_insensitive_substrings_of_the_message() {
        let lines = [
            "# yaml-language-server-disable Incorrect TYPE, not accepted",
            "x",
        ];
        assert_eq!(
            kept(&lines, vec![diag_on(1, "Incorrect type. Expected string")]),
            0
        );
        assert_eq!(kept(&lines, vec![diag_on(1, "Value is not accepted")]), 0);
        assert_eq!(kept(&lines, vec![diag_on(1, "Missing property")]), 1);
    }

    #[test]
    fn the_keyword_must_end_at_a_word_boundary() {
        assert_eq!(
            disable_specifiers_text("# yaml-language-server-disabled"),
            None
        );
        assert_eq!(
            disable_specifiers_text("# yaml-language-server-disable-all"),
            Some("-all")
        );
        assert_eq!(
            disable_specifiers_text("#yaml-language-server-disable"),
            Some("")
        );
        assert_eq!(
            disable_specifiers_text("a: 1 # yaml-language-server-disable"),
            None
        );
    }

    #[test]
    fn only_commas_leave_no_specifier_so_everything_is_suppressed() {
        let lines = ["# yaml-language-server-disable ,", "x"];
        assert_eq!(parse_specifiers(" , "), Vec::<String>::new());
        assert_eq!(kept(&lines, vec![diag_on(1, "a")]), 0);
    }

    #[test]
    fn line_zero_is_never_suppressed() {
        assert_eq!(
            kept(&["# yaml-language-server-disable"], vec![diag_on(0, "a")]),
            1
        );
    }
}
