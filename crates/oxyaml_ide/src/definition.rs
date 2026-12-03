//! `textDocument/definition`: port of `services/yamlDefinition.ts`.

use oxyaml_syntax::{LineCol, NodeKind, ParsedFile, TextRange};

use crate::anchors::{AnchorIndex, node_from_position};
use crate::cursor::match_offset_to_document;
use crate::doc_text::{Document, Range, Text};

/// A `LocationLink` within the requested document (`targetUri` is added by the server).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DefinitionLink {
    pub target_range: Range,
    pub target_selection_range: Range,
}

/// `YamlDefinition.getDefinition(document, params)`: returns the anchored target of the alias under `position`.
#[must_use]
pub fn definition(
    file: &ParsedFile,
    document: Document<'_>,
    position: LineCol,
) -> Option<Vec<DefinitionLink>> {
    let text = Text::new(document);
    let offset = text.offset_at(position);
    let (_, current_doc) = match_offset_to_document(offset, file)?;
    let node = node_from_position(current_doc, text, offset)?;
    if !matches!(node.kind, NodeKind::Alias(_)) {
        return None;
    }
    let index = AnchorIndex::build(current_doc);
    let target_idx = index.resolve_alias(node)?;
    let def_node = index.node(target_idx);
    let target_range = text.range_of(TextRange::new(def_node.range.start, def_node.range.end));
    let target_selection_range = text.range_of(TextRange::new(
        def_node.range.start,
        def_node.range.value_end,
    ));
    Some(vec![DefinitionLink {
        target_range,
        target_selection_range,
    }])
}

#[cfg(test)]
mod tests {
    use oxyaml_syntax::{ColumnUnit, LineIndex, ParseOptions, parse_with};

    use super::*;

    fn run(text: &str, line: u32, col: u32) -> Option<Vec<DefinitionLink>> {
        let index = LineIndex::new(text);
        let document = Document {
            text,
            line_index: &index,
            unit: ColumnUnit::Utf16,
        };
        let file = parse_with(text, &ParseOptions::default(), Some(text));
        definition(&file, document, LineCol { line, col })
    }

    // Translated from yls-src/test/yamlDefinition.test.ts
    #[test]
    fn should_not_provide_definition_for_non_anchor_node() {
        assert_eq!(run("foo: &bar some\naaa: *bar", 1, 2), None);
    }

    #[test]
    fn should_provide_definition_for_anchor() {
        assert_eq!(
            run("foo: &bar some\naaa: *bar", 1, 7),
            Some(vec![DefinitionLink {
                target_range: Range {
                    start: LineCol { line: 0, col: 10 },
                    end: LineCol { line: 1, col: 0 },
                },
                target_selection_range: Range {
                    start: LineCol { line: 0, col: 10 },
                    end: LineCol { line: 0, col: 14 },
                },
            }])
        );
    }
}
