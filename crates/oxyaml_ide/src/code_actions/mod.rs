//! yls `services/yamlCodeActions.ts`.

mod block_string_rewriter;
mod cst_stringify;
mod flow_style_rewriter;
mod key_order;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};

use indexmap::IndexMap;
use oxyaml_schema::{ERROR_CODE_ENUM_VALUE_MISMATCH, ERROR_CODE_PROPERTY_EXPECTED};
use oxyaml_syntax::errors::TAB_AS_INDENT;
use oxyaml_syntax::{
    AstId, LineCol, MAX_DEPTH, Node, NodeKind, ParsedFile, ScalarStyle, ScalarValue, Source,
    YamlDocument, cst, is_js_space,
};
use serde_json::{Value, json};

use self::block_string_rewriter::BlockStringRewriter;
use self::flow_style_rewriter::FlowStyleRewriter;
use crate::cursor::match_offset_to_document;
use crate::diagnostics::SOURCE;
use crate::diagnostics::style::{CODE_FLOW_MAP, CODE_FLOW_SEQ, CODE_MAP_KEY_ORDER};
use crate::doc_text::{Document, Range, Text, TextEdit, to_size};
use crate::edits::create_workspace_edit;
use crate::messages::UNUSED_ANCHOR;
use crate::yaml_scalar::{number_as_text, to_yaml_string_scalar};

/// `YamlCommands.JUMP_TO_SCHEMA` in yls `commands.ts`.
pub const JUMP_TO_SCHEMA: &str = "jumpToSchema";

const NO_INTERNAL_NODE: &str = "Cannot read properties of undefined (reading 'internalNode')";
const NO_LENGTH: &str = "Cannot read properties of undefined (reading 'length')";
const NO_OFFSET: &str = "Cannot read properties of undefined (reading 'offset')";
const NO_ROOT_PARENT: &str = "Cannot read properties of null (reading 'type')";
const NO_TYPE: &str = "Cannot read properties of undefined (reading 'type')";

/// Configuration consumed by `YamlCodeActions.configure` in yls `services/yamlCodeActions.ts`.
#[derive(Clone, Copy)]
pub struct CodeActionOptions<'a> {
    /// `None` is the server's JS `undefined` when no YAML editor indentation was set.
    pub indentation: Option<&'a str>,
    pub line_width: usize,
    pub show_document: bool,
}

/// Newlines stripped from shared CST start arrays by `getKeyOrderActions` in yls `services/yamlCodeActions.ts`.
#[derive(Debug, Default)]
pub struct CodeActionState {
    stripped_starts: Mutex<HashSet<usize>>,
}

struct YamlCodeActions<'a> {
    text: Text<'a>,
    file: &'a ParsedFile,
    uri: &'a str,
    options: CodeActionOptions<'a>,
}

/// `YamlCodeActions.getCodeAction` in yls `services/yamlCodeActions.ts`.
///
/// # Errors
/// Returns the message of an exception the reference handler raises for the same input.
pub fn get_code_action(
    document: Document<'_>,
    file: &ParsedFile,
    uri: &str,
    range: &Value,
    diagnostics: Value,
    options: CodeActionOptions<'_>,
    state: &CodeActionState,
) -> Result<Value, &'static str> {
    let Value::Array(mut diagnostics) = diagnostics else {
        return Ok(Value::Null);
    };
    let actions = YamlCodeActions {
        text: Text::new(document),
        file,
        uri,
        options,
    };
    let mut result = Vec::new();
    actions.get_convert_to_boolean_actions(&diagnostics, &mut result);
    actions.get_jump_to_schema_actions(&diagnostics, &mut result);
    actions.get_tab_to_space_converting(&diagnostics, &mut result);
    actions.get_unused_anchors_delete(&mut diagnostics, &mut result);

    let strings = actions.get_convert_string_to_block_style_nodes(range_from_json(range));
    let needs_tokens = !strings.is_empty()
        || diagnostics.iter().any(|diag| {
            matches!(
                diag["code"].as_str(),
                Some(CODE_FLOW_MAP | CODE_FLOW_SEQ | CODE_MAP_KEY_ORDER)
            )
        });
    if needs_tokens {
        let wrapped;
        let token_source = if document.text.chars().all(is_js_space)
            && file
                .documents
                .first()
                .is_some_and(|doc| doc.contents.is_some())
        {
            wrapped = format!("{{{}}}", document.text);
            wrapped.as_str()
        } else {
            document.text
        };
        cst::with_tokens(token_source, |tokens| {
            let tokens = TokenIndex::new(tokens);
            let mut stripped = state
                .stripped_starts
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            actions.get_convert_to_block_style_actions(
                &diagnostics,
                &tokens,
                &mut stripped,
                &mut result,
            )?;
            actions.get_convert_string_to_block_style_actions(strings, &tokens, &mut result)?;
            actions.get_key_order_actions(&diagnostics, &tokens, &mut stripped, &mut result)
        })?;
    }

    actions.get_quick_fix_for_property_or_value_mismatch(&diagnostics, &mut result)?;
    Ok(Value::Array(result))
}

impl YamlCodeActions<'_> {
    /// `getJumpToSchemaActions` in yls `services/yamlCodeActions.ts`.
    fn get_jump_to_schema_actions(&self, diagnostics: &[Value], result: &mut Vec<Value>) {
        if !self.options.show_document {
            return;
        }
        let mut by_schema = IndexMap::<&str, Vec<&Value>>::new();
        for diagnostic in diagnostics {
            if let Some(schemas) = diagnostic["data"]["schemaUri"].as_array() {
                for uri in schemas
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|uri| !uri.is_empty())
                {
                    by_schema.entry(uri).or_default().push(diagnostic);
                }
            }
        }
        let separator = |ch| ch == '/' || (cfg!(windows) && ch == '\\');
        for (uri, diagnostics) in by_schema {
            let basename = uri
                .trim_end_matches(separator)
                .rsplit(separator)
                .next()
                .unwrap_or("");
            result.push(json!({
                "title": format!("Jump to schema location ({basename})"),
                "command": {"title": "JumpToSchema", "command": JUMP_TO_SCHEMA, "arguments": [uri]},
                "diagnostics": diagnostics,
            }));
        }
    }

    /// `getTabToSpaceConverting` in yls `services/yamlCodeActions.ts`.
    fn get_tab_to_space_converting(&self, diagnostics: &[Value], result: &mut Vec<Value>) {
        let indentation = self.options.indentation.unwrap_or("undefined");
        let mut processed = HashSet::new();
        for diagnostic in diagnostics
            .iter()
            .filter(|diag| diag["message"] == TAB_AS_INDENT)
        {
            let Some(mut range) = range_from_json(&diagnostic["range"]) else {
                continue;
            };
            if !processed.insert(range.start.line) {
                continue;
            }
            let line = self
                .text
                .line_with_break(range.start.line as usize)
                .unwrap_or(self.text.text());
            let start =
                column_to_byte(line, range.start.col, self.text.unit()).unwrap_or(line.len());
            let width = range.end.col.saturating_sub(range.start.col);
            let replaced = if range.start.col <= range.end.col {
                line[start..]
                    .bytes()
                    .take(width as usize + 1)
                    .take_while(|b| *b == b'\t')
                    .count()
            } else {
                0
            };
            range.end.col = range.start.col.saturating_add(as_column(replaced));
            result.push(self.quick_fix(
                "Convert Tab to Spaces",
                range,
                indentation.repeat(replaced),
            ));
        }

        if processed.is_empty() {
            return;
        }
        let mut edits = Vec::new();
        for line in 0..=self.text.line_index().line_count() {
            let content = self.text.line_with_break(line).unwrap_or(self.text.text());
            let mut replaced = 0;
            let line = as_column(line);
            for (col, byte) in content.bytes().enumerate() {
                if byte == b'\t' {
                    replaced += 1;
                    continue;
                }
                if replaced != 0 {
                    edits.push(indent_edit(
                        line,
                        col - replaced,
                        col,
                        indentation.repeat(replaced),
                    ));
                    replaced = 0;
                }
                if byte != b' ' {
                    break;
                }
            }
            if replaced != 0 {
                edits.push(indent_edit(
                    line,
                    0,
                    self.text.line_length(line) as usize,
                    indentation.repeat(replaced),
                ));
            }
        }
        if !edits.is_empty() {
            result.push(json!({
                "title": "Convert all Tabs to Spaces",
                "kind": "quickfix",
                "edit": create_workspace_edit(self.uri, edits),
            }));
        }
    }

    /// `getUnusedAnchorsDelete` in yls `services/yamlCodeActions.ts`.
    fn get_unused_anchors_delete(&self, diagnostics: &mut [Value], result: &mut Vec<Value>) {
        for diagnostic in diagnostics {
            if diagnostic["source"] != SOURCE
                || !diagnostic["message"]
                    .as_str()
                    .is_some_and(|s| s.starts_with(UNUSED_ANCHOR))
            {
                continue;
            }
            let Some(mut range) = range_from_json(&diagnostic["range"]) else {
                continue;
            };
            let actual = self.text.get_text(
                self.text.offset_at(range.start),
                self.text.offset_at(range.end),
            );
            let line = self
                .text
                .line_with_break(range.end.line as usize)
                .unwrap_or(self.text.text());
            range.end.col = get_first_non_whitespace_character_after_offset(
                line,
                range.end.col,
                self.text.unit(),
            );
            let mut action = self.quick_fix(
                &format!("Delete unused anchor: {actual}"),
                range,
                String::new(),
            );
            diagnostic["range"]["end"]["character"] = json!(range.end.col);
            action["diagnostics"] = json!([diagnostic]);
            result.push(action);
        }
    }

    /// `getConvertToBooleanActions` in yls `services/yamlCodeActions.ts`.
    fn get_convert_to_boolean_actions(&self, diagnostics: &[Value], result: &mut Vec<Value>) {
        for diagnostic in diagnostics
            .iter()
            .filter(|diag| diag["message"] == "Incorrect type. Expected \"boolean\".")
        {
            let Some(range) = range_from_json(&diagnostic["range"]) else {
                continue;
            };
            let value = self.text.get_text(
                self.text.offset_at(range.start),
                self.text.offset_at(range.end),
            );
            let replacement = match value.to_ascii_lowercase().as_str() {
                "\"true\"" | "'true'" => "true",
                "\"false\"" | "'false'" => "false",
                _ => continue,
            };
            result.push(self.quick_fix("Convert to boolean", range, replacement.to_owned()));
        }
    }

    /// `getConvertToBlockStyleActions` in yls `services/yamlCodeActions.ts`.
    fn get_convert_to_block_style_actions(
        &self,
        diagnostics: &[Value],
        tokens: &TokenIndex<'_, '_>,
        stripped_starts: &mut HashSet<usize>,
        result: &mut Vec<Value>,
    ) -> Result<(), &'static str> {
        let rewriter = FlowStyleRewriter {
            indentation: self.options.indentation.unwrap_or("undefined"),
        };
        for diag in diagnostics {
            if !matches!(diag["code"].as_str(), Some(CODE_FLOW_MAP | CODE_FLOW_SEQ)) {
                continue;
            }
            let Some(range) = range_from_json(&diag["range"]) else {
                continue;
            };
            let (document, id) = self
                .get_node_for_diagnostic(range)?
                .ok_or(NO_INTERNAL_NODE)?;
            let node = document.ast.node(id);
            let (title, kind) = match node.type_name() {
                "object" => ("Convert to block style map", TokenKind::Map),
                "array" => ("Convert to block style sequence", TokenKind::Sequence),
                _ => continue,
            };
            let parent = node.parent.map(|id| document.ast.node(id).type_name());
            let Some(token) = tokens.get(node.offset.into(), kind) else {
                return Err(NO_TYPE);
            };
            let new_text = rewriter.write(token, parent, stripped_starts)?;
            let is_null = new_text.is_none();
            let mut action = self.quick_fix(title, range, new_text.unwrap_or_default());
            if is_null {
                action["edit"]["changes"][self.uri][0]["newText"] = Value::Null;
            }
            result.push(action);
        }
        Ok(())
    }

    /// The scalar visit in `getConvertStringToBlockStyleActions` in yls `services/yamlCodeActions.ts`.
    fn get_convert_string_to_block_style_nodes(
        &self,
        range: Option<Range>,
    ) -> Vec<(&Node, Cow<'_, str>)> {
        let (start, end) = range.map_or((0, usize::MAX), |range| {
            (
                self.text.offset_at(range.start),
                self.text.offset_at(range.end),
            )
        });
        let mut result = Vec::new();
        for document in &self.file.documents {
            let mut pending: Vec<_> = document.contents.iter().collect();
            while let Some(node) = pending.pop() {
                match &node.kind {
                    NodeKind::Map(map) => push_pairs(&mut pending, &map.items),
                    NodeKind::Seq(seq) => pending.extend(seq.items.iter().rev()),
                    NodeKind::PairSeq(seq) => push_pairs(&mut pending, &seq.items),
                    NodeKind::Alias(_) => {}
                    NodeKind::Scalar(scalar) => {
                        let from = usize::from(node.range.start);
                        let to = usize::from(node.range.end);
                        if !((start <= from && to <= end) || (from <= start && end <= to))
                            || !matches!(
                                scalar.style,
                                Some(ScalarStyle::QuoteSingle | ScalarStyle::QuoteDouble)
                            )
                        {
                            continue;
                        }
                        let value = match &scalar.value {
                            ScalarValue::String(value) => Cow::Borrowed(value.as_str()),
                            ScalarValue::LoneSurrogateString(value) => {
                                Cow::Owned(String::from_utf16_lossy(value))
                            }
                            _ => continue,
                        };
                        if value.contains('\n')
                            || value.encode_utf16().count() > self.options.line_width
                        {
                            result.push((node, value));
                        }
                    }
                }
            }
        }
        result
    }

    /// The scalar edits in `getConvertStringToBlockStyleActions` in yls `services/yamlCodeActions.ts`.
    fn get_convert_string_to_block_style_actions(
        &self,
        strings: Vec<(&Node, Cow<'_, str>)>,
        tokens: &TokenIndex<'_, '_>,
        result: &mut Vec<Value>,
    ) -> Result<(), &'static str> {
        for (node, value) in strings {
            let indentation = self.options.indentation.ok_or(NO_LENGTH)?;
            let Some(cst::Node::Scalar(token)) =
                tokens.get(node.range.start.into(), TokenKind::Quote)
            else {
                continue;
            };
            let range = Range {
                start: self.text.position_at(node.range.start),
                end: self.text.position_at(node.range.value_end),
            };
            let rewriter = BlockStringRewriter {
                indentation,
                max_line_length: self.options.line_width,
            };
            for (title, new_text) in [
                (
                    "Convert string to folded block string",
                    rewriter.write_folded_block_scalar(token, &value),
                ),
                (
                    "Convert string to literal block string",
                    rewriter.write_literal_block_scalar(token, &value),
                ),
            ] {
                if let Some(new_text) = new_text {
                    result.push(self.edit_action(title, "refactor", range, new_text));
                }
            }
        }
        Ok(())
    }

    /// `getKeyOrderActions` in yls `services/yamlCodeActions.ts`.
    fn get_key_order_actions(
        &self,
        diagnostics: &[Value],
        tokens: &TokenIndex<'_, '_>,
        stripped_starts: &mut HashSet<usize>,
        result: &mut Vec<Value>,
    ) -> Result<(), &'static str> {
        let mut sources = HashMap::new();
        for diag in diagnostics
            .iter()
            .filter(|diag| diag["code"] == CODE_MAP_KEY_ORDER)
        {
            let Some(range) = range_from_json(&diag["range"]) else {
                continue;
            };
            let Some((document, id)) = self.get_node_for_diagnostic(range)? else {
                continue;
            };
            let mut current = Some(id);
            while let Some(id) = current {
                let node = document.ast.node(id);
                current = node.parent;
                if node.type_name() != "object" {
                    continue;
                }
                let index = sources
                    .entry(document.range.start)
                    .or_insert_with(|| document.sources());
                let Some(Source::Node(source)) = index.get(node.source.index()) else {
                    break;
                };
                if source.sources().iter().any(|source| matches!(source, Source::Node(node) if
                    matches!(&node.kind, NodeKind::Scalar(scalar) if matches!(scalar.value, ScalarValue::MergeKey))))
                {
                    return Err("Symbol(<<) could not be cloned.");
                }
                let token = tokens
                    .get(source.range.start.into(), TokenKind::Map)
                    .ok_or(NO_TYPE)?;
                if let Some(edit) = key_order::sort_map(token, node.end().into(), stripped_starts) {
                    result.push(self.quick_fix(
                        "Fix key order for this map",
                        self.text.range_of(node.range()),
                        edit,
                    ));
                }
                break;
            }
        }
        Ok(())
    }

    /// `getQuickFixForPropertyOrValueMismatch` in yls `services/yamlCodeActions.ts`.
    fn get_quick_fix_for_property_or_value_mismatch(
        &self,
        diagnostics: &[Value],
        result: &mut Vec<Value>,
    ) -> Result<(), &'static str> {
        for diagnostic in diagnostics {
            let Some(values) = get_possible_quick_fix_values(diagnostic)? else {
                continue;
            };
            let Some(range) = range_from_json(&diagnostic["range"]) else {
                continue;
            };
            for value in values {
                let scalar = value.as_str().map_or_else(
                    || js_string(value, 0),
                    |value| to_yaml_string_scalar(value, false),
                );
                result.push(self.quick_fix(&scalar, range, scalar.clone()));
            }
        }
        Ok(())
    }

    /// `getNodeForDiagnostic` in yls `services/yamlCodeActions.ts`.
    fn get_node_for_diagnostic(
        &self,
        range: Range,
    ) -> Result<Option<(&YamlDocument, AstId)>, &'static str> {
        let start = self.text.offset_at(range.start);
        let end = self.text.offset_at(range.end);
        let (_, document) = match_offset_to_document(start, self.file)
            .ok_or("Cannot read properties of null (reading 'getNodeFromOffset')")?;
        let ast = &document.ast;
        let Some(mut id) = ast.node_from_offset(to_size(start), false) else {
            return Ok(None);
        };
        if start < end
            && ast.node(id).end() == to_size(start)
            && let Some(inside) = ast.node_from_offset(to_size(start + 1), false)
        {
            id = inside;
        }
        Ok(Some((document, id)))
    }

    fn quick_fix(&self, title: &str, range: Range, new_text: String) -> Value {
        self.edit_action(title, "quickfix", range, new_text)
    }

    fn edit_action(&self, title: &str, kind: &str, range: Range, new_text: String) -> Value {
        json!({
            "title": title,
            "kind": kind,
            "edit": create_workspace_edit(self.uri, [TextEdit { range, new_text }]),
        })
    }
}

/// `getPossibleQuickFixValues` in yls `services/yamlCodeActions.ts`.
fn get_possible_quick_fix_values(diagnostic: &Value) -> Result<Option<&[Value]>, &'static str> {
    let Some(data) = diagnostic.get("data") else {
        return Ok(None);
    };
    let key = match diagnostic["code"]
        .as_u64()
        .and_then(|code| u32::try_from(code).ok())
    {
        Some(ERROR_CODE_ENUM_VALUE_MISMATCH) => "values",
        Some(ERROR_CODE_PROPERTY_EXPECTED) => "properties",
        _ => return Ok(None),
    };
    if data.is_null() {
        return Err(if key == "values" {
            "Cannot use 'in' operator to search for 'values' in null"
        } else {
            "Cannot use 'in' operator to search for 'properties' in null"
        });
    }
    Ok(data[key].as_array().map(Vec::as_slice))
}

/// `String(value)` for JSON values in yls `services/yamlCodeActions.ts`.
fn js_string(value: &Value, depth: usize) -> String {
    match value {
        Value::Array(values) if depth < MAX_DEPTH => values
            .iter()
            .map(|value| {
                if value.is_null() {
                    String::new()
                } else {
                    js_string(value, depth + 1)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Array(_) => String::new(),
        Value::Object(_) => "[object Object]".to_owned(),
        Value::Number(number) => number_as_text(number),
        Value::String(string) => string.clone(),
        _ => value.to_string(),
    }
}

fn range_from_json(range: &Value) -> Option<Range> {
    let position = |pos: &Value| {
        Some(LineCol {
            line: u32::try_from(pos["line"].as_u64()?).ok()?,
            col: u32::try_from(pos["character"].as_u64()?).ok()?,
        })
    };
    Some(Range {
        start: position(&range["start"])?,
        end: position(&range["end"])?,
    })
}

fn as_column(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn indent_edit(line: u32, start: usize, end: usize, new_text: String) -> TextEdit {
    TextEdit {
        range: Range {
            start: LineCol {
                line,
                col: as_column(start),
            },
            end: LineCol {
                line,
                col: as_column(end),
            },
        },
        new_text,
    }
}

fn column_to_byte(line: &str, col: u32, unit: oxyaml_syntax::ColumnUnit) -> Option<usize> {
    if unit == oxyaml_syntax::ColumnUnit::Utf8 {
        return Some(col as usize).filter(|offset| line.is_char_boundary(*offset));
    }
    let mut units = 0;
    line.char_indices().find_map(|(offset, ch)| {
        let at = units;
        units += ch.len_utf16();
        (at == col as usize).then_some(offset)
    })
}

/// `getFirstNonWhitespaceCharacterAfterOffset` in yls `utils/strings.ts`.
fn get_first_non_whitespace_character_after_offset(
    line: &str,
    col: u32,
    unit: oxyaml_syntax::ColumnUnit,
) -> u32 {
    let col = col.saturating_add(1);
    let Some(start) = column_to_byte(line, col, unit) else {
        return col;
    };
    col.saturating_add(as_column(
        line[start..]
            .bytes()
            .take_while(|b| matches!(b, b' ' | b'\t'))
            .count(),
    ))
}

fn push_pairs<'a>(pending: &mut Vec<&'a Node>, pairs: &'a [oxyaml_syntax::Pair]) {
    for pair in pairs.iter().rev() {
        pending.extend(pair.value.as_ref());
        pending.push(&pair.key);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum TokenKind {
    Map,
    Sequence,
    Quote,
}

struct TokenIndex<'tree, 'src>(HashMap<(usize, TokenKind), &'tree cst::Node<'src>>);

impl<'tree, 'src> TokenIndex<'tree, 'src> {
    fn new(tokens: &'tree [cst::Node<'src>]) -> Self {
        let mut by_offset = HashMap::new();
        let mut work: Vec<_> = tokens
            .iter()
            .filter_map(|token| match token {
                cst::Node::Document(document) => document.value.as_deref(),
                _ => None,
            })
            .collect();
        while let Some(token) = work.pop() {
            let (offset, kind, items) = match token {
                cst::Node::BlockMap(block) => (block.offset, TokenKind::Map, &block.items),
                cst::Node::BlockSeq(block) => (block.offset, TokenKind::Sequence, &block.items),
                cst::Node::Flow(flow) => {
                    let kind = if flow.start.ty == cst::Ty::FlowMapStart {
                        TokenKind::Map
                    } else {
                        TokenKind::Sequence
                    };
                    (flow.offset, kind, &flow.items)
                }
                cst::Node::Scalar(scalar)
                    if matches!(
                        scalar.ty,
                        cst::Ty::SingleQuotedScalar | cst::Ty::DoubleQuotedScalar
                    ) =>
                {
                    by_offset.insert((scalar.offset, TokenKind::Quote), token);
                    continue;
                }
                _ => continue,
            };
            by_offset.insert((offset, kind), token);
            for item in items {
                if let cst::Key::Node(key) = &item.key {
                    work.push(&**key);
                }
                work.extend(item.value.as_deref());
            }
        }
        Self(by_offset)
    }

    fn get(&self, offset: usize, kind: TokenKind) -> Option<&'tree cst::Node<'src>> {
        self.0.get(&(offset, kind)).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxyaml_syntax::{ParseOptions, parse_with};

    /// yls `test/flow-style-rewriter.test.ts`.
    #[test]
    fn yls_flow_style_rewriter() {
        let cases: Vec<Value> = serde_json::from_str(include_str!(
            "../../tests/fixtures/code_actions/flow-style-rewriter.json"
        ))
        .unwrap();
        for case in cases {
            let input = case["input"].as_str().unwrap();
            let offset = case["offset"].as_u64().unwrap().try_into().unwrap();
            let file = parse_with(input, &ParseOptions::default(), Some(input));
            let ast = &file.documents[0].ast;
            let node = ast.node(ast.node_from_offset(to_size(offset), false).unwrap());
            let parent_type = node.parent.map(|id| ast.node(id).type_name());
            let actual = cst::with_tokens(input, |tokens| {
                let index = TokenIndex::new(tokens);
                let token = match node.type_name() {
                    "object" => index.get(node.offset.into(), TokenKind::Map).unwrap(),
                    "array" => index.get(node.offset.into(), TokenKind::Sequence).unwrap(),
                    _ => {
                        let cst::Node::Document(document) = &tokens[0] else {
                            panic!("expected document")
                        };
                        let cst::Node::BlockMap(map) = document.value.as_deref().unwrap() else {
                            panic!("expected map")
                        };
                        let cst::Key::Node(key) = &map.items[0].key else {
                            panic!("expected key")
                        };
                        key
                    }
                };
                FlowStyleRewriter { indentation: "  " }.write(
                    token,
                    parent_type,
                    &mut HashSet::new(),
                )
            });
            assert_eq!(json!(actual.unwrap()), case["expected"], "{}", case["name"]);
        }
    }
}
