//! `services/validation/unused-anchors.js`: anchors nothing refers to and aliases without an anchor, both as
//! information hints.
//!
//! yls reads the anchor's own token from the CST (`srcToken`) of the node's parent, and that has quirks which are
//! reproduced here from the composed tree via [`crate::anchors`].

use oxyaml_syntax::{NodeKind, YamlDocument};

use super::positions::Positions;
use super::{Diagnostic, DiagnosticCode, Range, SOURCE, Severity, Tag, Thrown};
use crate::anchors::{AnchorEntry, AnchorIndex};
use crate::messages;

/// `UnusedAnchorsValidator.validate(document, yamlDoc)`.
pub(super) fn validate(
    document: &YamlDocument,
    text: &str,
    positions: &Positions<'_>,
) -> Result<Vec<Diagnostic>, Thrown> {
    let index = AnchorIndex::build(document);
    let entries = index.entries();
    let mut used = vec![false; entries.len()];
    let mut unresolved = Vec::new();
    for entry in entries {
        if let AnchorEntry::Alias { node, resolved, .. } = entry {
            match resolved {
                Some(found) => used[*found] = true,
                None => unresolved.push(*node),
            }
        }
    }

    let mut result = Vec::new();
    for (entry_idx, entry) in entries.iter().enumerate() {
        if !matches!(entry, AnchorEntry::Anchored { .. }) || used[entry_idx] {
            continue;
        }
        if let Some(token) = index.anchor_token(entry_idx, false).map_err(|_| Thrown)? {
            let range = token.first_range;
            let source = text
                .get(range.start().into()..range.end().into())
                .unwrap_or("");
            result.push(hint(
                positions,
                usize::from(range.start()),
                usize::from(range.end()),
                messages::unused_anchor(source),
            ));
        }
    }
    for node in unresolved {
        let NodeKind::Alias(alias) = &node.kind else {
            continue;
        };
        result.push(hint(
            positions,
            node.range.start.into(),
            node.range.value_end.into(),
            messages::unresolved_alias(&alias.source),
        ));
    }
    Ok(result)
}

fn hint(positions: &Positions<'_>, start: usize, end: usize, message: String) -> Diagnostic {
    Diagnostic {
        range: Range {
            start: positions.position_at(start),
            end: positions.position_at(end),
        },
        message,
        severity: Severity::Information,
        code: DiagnosticCode::Number(0),
        source: SOURCE.into(),
        tags: vec![Tag::Unnecessary],
        related: None,
        data: None,
    }
}

#[cfg(test)]
mod tests {
    use oxyaml_syntax::{ColumnUnit, LineIndex, ParseOptions, parse};

    use super::super::Document;
    use super::*;

    fn run(text: &str) -> Vec<String> {
        let index = LineIndex::new(text);
        let document = Document {
            text,
            line_index: &index,
            unit: ColumnUnit::Utf16,
        };
        let positions = Positions::new(document, text);
        let file = parse(text, &ParseOptions::default());
        let mut out = Vec::new();
        for d in &file.documents {
            match validate(d, text, &positions) {
                Ok(diagnostics) => out.extend(diagnostics.iter().map(|d| {
                    format!(
                        "{}:{}-{}:{} {}",
                        d.range.start.line,
                        d.range.start.col,
                        d.range.end.line,
                        d.range.end.col,
                        d.message
                    )
                })),
                Err(Thrown) => out.push("throw".to_owned()),
            }
        }
        out
    }

    #[test]
    fn used_anchor_is_quiet_and_alias_before_anchor_is_unresolved() {
        assert_eq!(run("a: &x 1\nb: *x\n"), Vec::<String>::new());
        assert_eq!(
            run("b: *x\na: &x 1\n"),
            [
                "1:3-1:5 Unused anchor \"&x\"",
                "0:3-0:5 Unresolved alias \"*x\""
            ]
        );
    }

    #[test]
    fn the_last_anchor_before_the_alias_is_the_one_used() {
        assert_eq!(
            run("- &x 1\n- &x 2\n- *x\n"),
            ["0:2-0:4 Unused anchor \"&x\""]
        );
    }

    #[test]
    fn an_anchored_value_with_an_anchored_key_is_reported_at_the_key() {
        assert_eq!(
            run("&k key: &v val\n"),
            [
                "0:0-0:2 Unused anchor \"&k\"",
                "0:0-0:2 Unused anchor \"&k\""
            ]
        );
    }

    #[test]
    fn an_unused_anchor_in_a_flow_sequence_throws() {
        assert_eq!(run("a: [&x 1, 2]\n"), ["throw"]);
        assert_eq!(run("a: [&x 1, *x]\n"), Vec::<String>::new());
    }

    #[test]
    fn the_root_node_anchor_has_no_source_token() {
        assert_eq!(run("&r a: 1\n").len(), 1);
        assert_eq!(run("--- &r\na: 1\n"), Vec::<String>::new());
    }
}
