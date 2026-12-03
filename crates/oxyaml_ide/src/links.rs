//! `textDocument/documentLink`: port of `services/yamlLinks.ts`.

use oxyaml_syntax::{Ast, AstId, AstKind, JsString, ParsedFile, TextRange};

use crate::doc_text::{Document, Range, Text, to_size};

/// A single `DocumentLink` pointing to an internal JSON-pointer target.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DocumentLink {
    pub range: Range,
    pub target: String,
}

/// `YamlLinks.findLinks(document)`: resolves `$ref` JSON-pointer links across all YAML documents in the file.
#[must_use]
pub fn document_links(file: &ParsedFile, document: Document<'_>, uri: &str) -> Vec<DocumentLink> {
    let text = Text::new(document);
    let mut links = Vec::new();
    for yaml_doc in &file.documents {
        find_document_links(text, &yaml_doc.ast, uri, &mut links);
    }
    links
}

fn find_document_links(text: Text<'_>, ast: &Ast, uri: &str, links: &mut Vec<DocumentLink>) {
    ast.visit(|_id, node| {
        if let AstKind::Property {
            key: Some(key_id),
            value: Some(val_id),
        } = node.kind
            && matches!(&ast.node(key_id).kind, AstKind::String(JsString::Valid(k)) if k == "$ref")
            && let AstKind::String(path) = &ast.node(val_id).kind
            && let Some(target_id) = find_target_node(ast, path)
        {
            let target_pos = text.position_at(ast.node(target_id).offset);
            let val_node = ast.node(val_id);
            let start = usize::from(val_node.offset) + 1;
            let end = usize::from(val_node.end()).saturating_sub(1);
            links.push(DocumentLink {
                target: format!("{uri}#{},{}", target_pos.line + 1, target_pos.col + 1),
                range: text.range_of(TextRange::new(to_size(start), to_size(end))),
            });
        }
        true
    });
}

fn find_target_node(ast: &Ast, path: &JsString) -> Option<AstId> {
    let tokens = parse_json_pointer(path)?;
    let root = ast.root()?;
    find_node(ast, &tokens, root)
}

fn find_node(ast: &Ast, pointer: &[JsString], node_id: AstId) -> Option<AstId> {
    let Some((token, rest)) = pointer.split_first() else {
        return Some(node_id);
    };
    match &ast.node(node_id).kind {
        AstKind::Object { properties } => {
            let prop_id = properties.iter().copied().find(|&prop_id| {
                let AstKind::Property {
                    key: Some(key_id), ..
                } = ast.node(prop_id).kind
                else {
                    return false;
                };
                matches!(&ast.node(key_id).kind, AstKind::String(s) if s == token)
            })?;
            let AstKind::Property {
                value: Some(val_id),
                ..
            } = ast.node(prop_id).kind
            else {
                return None;
            };
            find_node(ast, rest, val_id)
        }
        AstKind::Array { items } => {
            let JsString::Valid(token_str) = token else {
                return None;
            };
            let index = parse_array_index(token_str)?;
            let item_id = *items.get(index)?;
            find_node(ast, rest, item_id)
        }
        _ => None,
    }
}

/// Matches `/^(0|[1-9][0-9]*)$/`.
fn parse_array_index(token: &str) -> Option<usize> {
    if token == "0" {
        return Some(0);
    }
    let first = token.bytes().next()?;
    if !matches!(first, b'1'..=b'9') || !token.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    token.parse::<usize>().ok()
}

fn parse_json_pointer(path: &JsString) -> Option<Vec<JsString>> {
    match path {
        JsString::Valid(s) => {
            if s == "#" {
                return Some(Vec::new());
            }
            let rest = s.strip_prefix("#/")?;
            Some(
                rest.split('/')
                    .map(|part| JsString::Valid(unescape(part)))
                    .collect(),
            )
        }
        JsString::Lone(units) => {
            if units.as_slice() == [u16::from(b'#')] {
                return Some(Vec::new());
            }
            let rest = units.strip_prefix(&[u16::from(b'#'), u16::from(b'/')])?;
            Some(
                rest.split(|&u| u == u16::from(b'/'))
                    .map(unescape_units)
                    .collect(),
            )
        }
    }
}

fn unescape(segment: &str) -> String {
    segment.replace("~1", "/").replace("~0", "~")
}

fn unescape_units(segment: &[u16]) -> JsString {
    const TILDE: u16 = b'~' as u16;
    const ZERO: u16 = b'0' as u16;
    const ONE: u16 = b'1' as u16;
    const SLASH: u16 = b'/' as u16;

    // `~1` -> `/` before `~0` -> `~`, matching `str.replace(/~1/g, '/').replace(/~0/g, '~')`.
    let mut after_slash = Vec::with_capacity(segment.len());
    let mut i = 0;
    while i < segment.len() {
        if segment[i] == TILDE && segment.get(i + 1) == Some(&ONE) {
            after_slash.push(SLASH);
            i += 2;
        } else {
            after_slash.push(segment[i]);
            i += 1;
        }
    }
    let mut out = Vec::with_capacity(after_slash.len());
    let mut j = 0;
    while j < after_slash.len() {
        if after_slash[j] == TILDE && after_slash.get(j + 1) == Some(&ZERO) {
            out.push(TILDE);
            j += 2;
        } else {
            out.push(after_slash[j]);
            j += 1;
        }
    }
    JsString::from_units(out)
}

#[cfg(test)]
mod tests {
    use oxyaml_syntax::{ColumnUnit, LineCol, LineIndex, ParseOptions, parse_with};

    use super::*;

    const TEST_URI: &str = "file://~/Desktop/vscode-k8s/test.yaml";

    fn find_links(text: &str) -> Vec<DocumentLink> {
        let index = LineIndex::new(text);
        let document = Document {
            text,
            line_index: &index,
            unit: ColumnUnit::Utf16,
        };
        let file = parse_with(text, &ParseOptions::default(), Some(text));
        document_links(&file, document, TEST_URI)
    }

    // Translated from yls-src/test/findLinks.test.ts
    #[test]
    fn find_source_definition() {
        let content = "definitions:\n  link:\n    type: string\ntype: object\nproperties:\n  uri:\n    $ref: '#/definitions/link'\n";
        let results = find_links(content);
        assert_eq!(results.len(), 1);
        assert_eq!(
            results[0].range,
            Range {
                start: LineCol { line: 6, col: 11 },
                end: LineCol { line: 6, col: 29 },
            }
        );
        assert_eq!(
            results[0].target,
            "file://~/Desktop/vscode-k8s/test.yaml#3,5"
        );
    }

    #[test]
    fn should_work_with_flow_map() {
        let content = "f: {ffff: fff, aa: [ddd, drr: {}]}";
        let results = find_links(content);
        assert_eq!(results.len(), 0);
    }
}
