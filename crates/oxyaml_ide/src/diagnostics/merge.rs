//! The merge and dedup loop of `doValidation`.

use std::collections::HashSet;

use super::Diagnostic;

struct Slot {
    diagnostic: Diagnostic,
    /// False for a diagnostic that was a duplicate by signature: yls still compares the next one with it.
    kept: bool,
}

/// A diagnostic with the message of the previous one, starting on the line where that one ends and ending in another
/// column, extends the previous one instead of being listed; of the rest, only the first with a start position and
/// message stays.
pub(super) fn merge_and_dedup(all: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let mut slots: Vec<Slot> = Vec::with_capacity(all.len());
    let mut signatures = HashSet::new();
    for diagnostic in all {
        if let Some(previous) = slots.last_mut().map(|slot| &mut slot.diagnostic)
            && previous.message == diagnostic.message
            && previous.range.end.line == diagnostic.range.start.line
            && previous.range.end.col.abs_diff(diagnostic.range.end.col) >= 1
        {
            previous.range.end = diagnostic.range.end;
            continue;
        }
        let signature = (
            diagnostic.range.start.line,
            diagnostic.range.start.col,
            diagnostic.message.clone(),
        );
        let kept = signatures.insert(signature);
        slots.push(Slot { diagnostic, kept });
    }
    slots
        .into_iter()
        .filter(|slot| slot.kept)
        .map(|slot| slot.diagnostic)
        .collect()
}

#[cfg(test)]
mod tests {
    use oxyaml_syntax::LineCol;

    use super::super::{DiagnosticCode, Range, SOURCE, Severity};
    use super::*;

    fn diag(message: &str, start: (u32, u32), end: (u32, u32)) -> Diagnostic {
        Diagnostic {
            range: Range {
                start: LineCol {
                    line: start.0,
                    col: start.1,
                },
                end: LineCol {
                    line: end.0,
                    col: end.1,
                },
            },
            message: message.to_owned(),
            severity: Severity::Error,
            code: DiagnosticCode::Number(0),
            source: SOURCE.into(),
            tags: Vec::new(),
            related: None,
            data: None,
        }
    }

    #[test]
    fn same_message_starting_on_the_end_line_of_the_previous_one_extends_it() {
        let got = merge_and_dedup(vec![diag("m", (0, 1), (0, 4)), diag("m", (0, 6), (0, 9))]);
        assert_eq!(got, [diag("m", (0, 1), (0, 9))]);
    }

    #[test]
    fn same_end_column_does_not_merge_and_the_signature_decides() {
        let got = merge_and_dedup(vec![
            diag("m", (0, 1), (0, 4)),
            diag("m", (0, 1), (0, 4)),
            diag("m", (0, 2), (0, 4)),
        ]);
        assert_eq!(got, [diag("m", (0, 1), (0, 4)), diag("m", (0, 2), (0, 4))]);
    }

    #[test]
    fn a_duplicate_by_signature_is_still_the_previous_diagnostic_of_the_next_comparison() {
        // the second is dropped as a duplicate; the third extends it (not the first), so the extension is lost
        let got = merge_and_dedup(vec![
            diag("m", (0, 1), (0, 4)),
            diag("m", (0, 1), (0, 4)),
            diag("m", (0, 7), (0, 9)),
        ]);
        assert_eq!(got, [diag("m", (0, 1), (0, 4))]);
    }

    #[test]
    fn a_different_message_or_line_is_kept() {
        let got = merge_and_dedup(vec![
            diag("a", (0, 0), (0, 3)),
            diag("b", (0, 0), (0, 5)),
            diag("b", (1, 0), (1, 6)),
        ]);
        assert_eq!(got.len(), 3);
    }
}
