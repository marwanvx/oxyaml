//! Position and patch information needed to expose an incomplete key to schema matching.

use oxyaml_syntax::{Ast, AstId, AstKind, LineCol, ParsedFile};

use crate::doc_text::{Document, Range, Text};

pub(super) struct CompletionContext {
    pub(super) doc_index: usize,
    pub(super) line_content: String,
    pub(super) overwrite_range: Range,
    pub(super) existing_key_text: String,
    pub(super) current_property_key: Option<String>,
    pub(super) has_colon: bool,
    pub(super) synthetic_key: Option<String>,
    pub(super) patched_text: Option<String>,
    pub(super) array_prefix_indentation: String,
    pub(super) sequence_indent_compensation: String,
    pub(super) original_node: Option<AstId>,
    pub(super) current_key_is_falsey: bool,
    pub(super) empty_node: bool,
    pub(super) is_key_position: bool,
    pub(super) skip: bool,
}

impl CompletionContext {
    pub(super) fn detect(
        document: Document<'_>,
        file: &ParsedFile,
        position: LineCol,
        indentation: &str,
    ) -> Option<Self> {
        let text = Text::new(document);
        let offset = text.offset_at(position);
        let doc_index = file
            .documents
            .iter()
            .position(|doc| {
                let start = usize::from(doc.range.start);
                let end = usize::from(doc.range.end);
                start <= offset && offset <= end
            })
            .or_else(|| (file.documents.len() == 1).then_some(0))?;
        let line_content = text.line_content(position.line)?.to_owned();
        let line_start = text.line_start(position.line as usize);
        let cursor = offset.saturating_sub(line_start).min(line_content.len());
        let suffix = line_content.get(cursor..)?;
        let current_word = current_word(document.text, offset);
        let word_start = offset.saturating_sub(current_word.len());
        let word_end = word_end(document.text, offset);
        let after_spaces = !suffix.is_empty() && suffix.bytes().all(|byte| byte == b' ');
        let flow_key_position = flow_map_key_context(document.text, offset);
        let is_key_position = flow_key_position
            || (!has_unquoted_colon(&line_content[..cursor])
                && !line_content.trim_start().starts_with('#'));
        let skip = offset > 0 && document.text.as_bytes().get(offset - 1) == Some(&b':');
        let line_colon = find_unquoted_colon(&line_content);
        let has_colon = line_content.contains(':');
        let current_property_key = (!flow_key_position
            && is_key_position
            && line_colon.is_some_and(|colon| colon >= cursor))
        .then(|| line_colon.map(|colon| property_name(&line_content, colon)))
        .flatten();
        let ast = &file.documents[doc_index].ast;
        let current_key_is_falsey =
            current_property_key.is_some() && is_falsey_map_key_at_offset(ast, offset);
        let original_node = if line_content.trim().is_empty() {
            find_closest_node_before_offset(ast, text, position, indentation)
        } else {
            u32::try_from(offset)
                .ok()
                .and_then(|offset| ast.node_from_offset(oxyaml_syntax::TextSize::new(offset), true))
        };
        let array_prefix_indentation = if line_content.trim() == "-"
            && cursor == line_content.len()
            && !line_content.ends_with(' ')
        {
            " ".to_owned()
        } else {
            String::new()
        };

        let line_end = line_start.saturating_add(line_content.len());
        let (edit_start, edit_end, end_at_line_length) = if line_content.trim() == "-"
            && cursor == line_content.len()
            && !line_content.ends_with(' ')
        {
            (offset, offset, false)
        } else if is_key_position && (!current_word.is_empty() || word_end > offset) {
            (
                word_start,
                if after_spaces { line_end } else { word_end },
                after_spaces,
            )
        } else {
            (
                offset,
                if after_spaces { line_end } else { offset },
                after_spaces,
            )
        };
        let mut overwrite_range = Range {
            start: text.position_at(edit_start),
            end: if end_at_line_length {
                LineCol {
                    line: position.line,
                    col: text.line_length(position.line),
                }
            } else if current_word.is_empty() && word_end == offset {
                position
            } else {
                text.position_at(edit_end)
            },
        };
        let scalar_node = u32::try_from(offset).ok().and_then(|offset| {
            file.documents[doc_index]
                .ast
                .node_from_offset(oxyaml_syntax::TextSize::new(offset), true)
        });
        if is_key_position
            && !flow_key_position
            && current_property_key.is_none()
            && line_content.trim() != "-"
            && let Some(node) = scalar_node
            && file.documents[doc_index]
                .ast
                .node(node)
                .parent
                .is_some_and(|parent| {
                    matches!(
                        file.documents[doc_index].ast.node(parent).kind,
                        AstKind::Array { .. }
                    )
                })
            && matches!(
                file.documents[doc_index].ast.node(node).kind,
                AstKind::String(_)
                    | AstKind::Number { .. }
                    | AstKind::Boolean { .. }
                    | AstKind::Null
            )
        {
            let node = file.documents[doc_index].ast.node(node);
            let node_start = usize::from(node.offset);
            let node_end = usize::from(node.end());
            if node_start <= offset && offset <= node_end {
                overwrite_range = Range {
                    start: text.position_at(node_start),
                    end: text.position_at(node_end),
                };
            }
        }
        let existing_key_text = text
            .get_text(
                text.offset_at(overwrite_range.start),
                text.offset_at(overwrite_range.end),
            )
            .to_owned();
        let sequence_indent_compensation = sequence_item_indent_compensation(
            &file.documents[doc_index].ast,
            offset,
            document.text,
            overwrite_range,
        );
        let empty_node = original_node.is_none_or(|node| {
            matches!(ast.node(node).kind, AstKind::Null)
                || matches!(
                    &ast.node(node).kind,
                    AstKind::Object { properties } if properties.is_empty()
                )
        });

        let (synthetic_key, patched_text) = if flow_key_position && !skip {
            let sentinel = unique_sentinel(document.text);
            let mut patched = String::with_capacity(document.text.len() + sentinel.len() + 8);
            patched.push_str(&document.text[..word_start]);
            patched.push_str(&sentinel);
            if !flow_has_key_colon(document.text, word_end) {
                patched.push_str(": null");
            }
            patched.push_str(&document.text[word_end..]);
            (Some(sentinel), Some(patched))
        } else if line_content.trim().is_empty() && !document.text.trim().is_empty() {
            (None, None)
        } else if is_key_position && !skip && current_property_key.is_some() {
            (None, None)
        } else if is_key_position && !skip {
            let sentinel = unique_sentinel(document.text);
            let indent_len = line_content.len() - line_content.trim_start().len();
            let indent = if indent_len == 0 && line_content.is_empty() {
                infer_blank_line_indentation(text, position.line, indentation)
            } else {
                line_content[..indent_len].to_owned()
            };
            let trimmed = &line_content[indent_len..];
            let has_dash = trimmed.starts_with('-')
                && trimmed[1..].chars().next().is_none_or(char::is_whitespace);
            let prefix = if has_dash {
                format!("{indent}- ")
            } else {
                indent
            };
            let line_start = line_start.min(document.text.len());
            let line_end = line_end.min(document.text.len());
            let mut patched = String::with_capacity(document.text.len() + sentinel.len() + 8);
            patched.push_str(&document.text[..line_start]);
            patched.push_str(&prefix);
            patched.push_str(&sentinel);
            patched.push(':');
            patched.push_str(&document.text[line_end..]);
            (Some(sentinel), Some(patched))
        } else {
            (None, None)
        };

        Some(Self {
            doc_index,
            line_content,
            overwrite_range,
            existing_key_text,
            current_property_key,
            has_colon,
            synthetic_key,
            patched_text,
            array_prefix_indentation,
            sequence_indent_compensation,
            original_node,
            current_key_is_falsey,
            empty_node,
            is_key_position,
            skip,
        })
    }
}

fn is_falsey_map_key_at_offset(ast: &Ast, offset: usize) -> bool {
    ast.ids().any(|id| {
        let AstKind::Property { key: Some(key), .. } = ast.node(id).kind else {
            return false;
        };
        let node = ast.node(key);
        if offset < usize::from(node.offset) || offset > usize::from(node.end()) {
            return false;
        }
        match &node.kind {
            AstKind::String(value) => value.to_lossy().is_empty(),
            AstKind::Number { value, .. } => *value == 0.0 || value.is_nan(),
            AstKind::Boolean { value, .. } => !value,
            AstKind::Null => true,
            _ => false,
        }
    })
}

fn find_closest_node_before_offset(
    ast: &Ast,
    text: Text<'_>,
    position: LineCol,
    indentation: &str,
) -> Option<AstId> {
    let source = text.text();
    let offset = text.offset_at(position);
    let offset = u32::try_from(offset).ok()?;
    let closest = ast
        .ids()
        .filter(|id| effective_node_end(ast.node(*id), source) <= offset)
        .min_by_key(|id| {
            let node = ast.node(*id);
            (
                offset.saturating_sub(effective_node_end(node, source)),
                u32::MAX.saturating_sub(u32::from(node.offset)),
            )
        })?;
    if matches!(ast.node(closest).kind, AstKind::Null) {
        return Some(closest);
    }
    Some(find_proper_parent_by_indentation(
        ast,
        text,
        position.col as usize,
        indentation.len(),
        closest,
    ))
}

fn find_proper_parent_by_indentation(
    ast: &Ast,
    text: Text<'_>,
    indentation: usize,
    configured_indentation: usize,
    mut node: AstId,
) -> AstId {
    let mut root_parent = None;
    let start_position = text.position_at(ast.node(node).offset);
    let current_line = text
        .line_content(start_position.line)
        .unwrap_or_default()
        .trim()
        .to_owned();
    loop {
        if matches!(ast.node(node).kind, AstKind::Property { .. }) {
            root_parent = Some(node);
            let Some(parent) = ast.node(node).parent else {
                return node;
            };
            node = parent;
            continue;
        }

        let start = ast.node(node).offset;
        let start_position = text.position_at(start);
        let line = text.line_content(start_position.line).unwrap_or_default();
        let mut node_indentation = start_position.col as usize;
        if current_line.starts_with('-')
            && indentation == configured_indentation
            && current_line == line.trim()
        {
            node_indentation = node_indentation.saturating_add(indentation);
        }
        if node_indentation > indentation && node_indentation > 0 {
            if let Some(parent) = ast.node(node).parent {
                node = parent;
                continue;
            }
        } else if node_indentation < indentation {
            if let Some(value) = ast
                .node(node)
                .parent
                .and_then(|parent| property_value(ast, parent))
            {
                return value;
            }
            if let Some(value) = root_parent.and_then(|parent| property_value(ast, parent)) {
                return value;
            }
        } else {
            return node;
        }
        return node;
    }
}

fn property_value(ast: &Ast, property: AstId) -> Option<AstId> {
    match ast.node(property).kind {
        AstKind::Property { value, .. } => value,
        _ => None,
    }
}

fn effective_node_end(node: &oxyaml_syntax::AstNode, source: &str) -> u32 {
    let end = usize::from(node.end()).min(source.len());
    let end = source[..end].trim_end_matches(['\r', '\n']).len();
    u32::try_from(end).unwrap_or(u32::MAX)
}

fn infer_blank_line_indentation(text: Text<'_>, line: u32, indentation: &str) -> String {
    for previous in (0..line).rev() {
        let Some(content) = text.line_content(previous) else {
            continue;
        };
        let trimmed = content.trim_end();
        if trimmed.trim().is_empty() || trimmed.trim_start().starts_with('#') {
            continue;
        }
        let indent_len = content.len() - content.trim_start().len();
        let current_indent = &content[..indent_len];
        if trimmed.ends_with(':') || trimmed.trim_start() == "-" {
            return format!("{current_indent}{indentation}");
        }
        break;
    }
    let mut next = line.saturating_add(1);
    while let Some(content) = text.line_content(next) {
        let trimmed = content.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            next = next.saturating_add(1);
            continue;
        }
        let indent_len = content.len() - trimmed.len();
        return content[..indent_len].to_owned();
    }
    String::new()
}

fn sequence_item_indent_compensation(
    ast: &Ast,
    offset: usize,
    source: &str,
    overwrite_range: Range,
) -> String {
    let Ok(offset) = u32::try_from(offset) else {
        return String::new();
    };
    let Some(mut item) = ast.node_from_offset(oxyaml_syntax::TextSize::new(offset), true) else {
        return String::new();
    };
    loop {
        let Some(parent) = ast.node(item).parent else {
            return String::new();
        };
        if matches!(ast.node(parent).kind, AstKind::Array { .. }) {
            break;
        }
        item = parent;
    }
    let node = ast.node(item);
    let start = usize::from(node.offset);
    let end = usize::from(node.end());
    let Some(dash) = source
        .get(..start.min(source.len()))
        .and_then(|prefix| prefix.rfind('-'))
    else {
        return String::new();
    };
    let overwritten_units = overwrite_range
        .end
        .col
        .saturating_sub(overwrite_range.start.col) as usize;
    let node_end = end.min(source.len());
    let node_end_units = source[..node_end].encode_utf16().count();
    let compensation_end_units = node_end_units.saturating_sub(overwritten_units);
    let compensation_end = byte_offset_at_utf16(source, compensation_end_units);
    let suffix = source
        .get(dash.saturating_add(1)..compensation_end)
        .unwrap_or_default();
    format!(" {suffix}")
}

fn byte_offset_at_utf16(source: &str, wanted_units: usize) -> usize {
    let mut units = 0_usize;
    for (offset, ch) in source.char_indices() {
        let next_units = units.saturating_add(ch.len_utf16());
        if next_units > wanted_units {
            return offset;
        }
        units = next_units;
        if units == wanted_units {
            return offset.saturating_add(ch.len_utf8());
        }
    }
    source.len()
}

fn current_word(text: &str, offset: usize) -> String {
    let end = offset.min(text.len());
    let start = text[..end]
        .char_indices()
        .rev()
        .take_while(|(_, ch)| !is_word_delimiter(*ch))
        .last()
        .map_or(end, |(idx, _)| idx);
    text.get(start..end).unwrap_or_default().to_owned()
}

fn word_end(text: &str, offset: usize) -> usize {
    let mut end = offset.min(text.len());
    for (relative, ch) in text.get(end..).unwrap_or_default().char_indices() {
        if is_word_delimiter(ch) {
            break;
        }
        end = offset
            .saturating_add(relative)
            .saturating_add(ch.len_utf8());
    }
    end
}

fn is_word_delimiter(ch: char) -> bool {
    matches!(
        ch,
        ' ' | '\t' | '\n' | '\r' | '\u{000b}' | '"' | ':' | '{' | '[' | ',' | ']' | '}'
    )
}

fn has_unquoted_colon(text: &str) -> bool {
    find_unquoted_colon(text).is_some()
}

fn find_unquoted_colon(text: &str) -> Option<usize> {
    let mut quote = None;
    let mut escaped = false;
    for (index, byte) in text.bytes().enumerate() {
        if let Some(q) = quote {
            if q == b'"' && byte == b'\\' && !escaped {
                escaped = true;
                continue;
            }
            if byte == q && !escaped {
                quote = None;
            }
            escaped = false;
            continue;
        }
        match byte {
            b'\'' | b'"' => quote = Some(byte),
            b':' => return Some(index),
            _ => {}
        }
    }
    None
}

fn property_name(line: &str, colon: usize) -> String {
    let indent_len = line.len() - line.trim_start().len();
    let mut key = line[indent_len..colon].trim();
    if let Some(after_dash) = key.strip_prefix('-')
        && after_dash.starts_with(char::is_whitespace)
    {
        key = after_dash.trim_start();
    }
    if key.len() >= 2 {
        let first = key.as_bytes()[0];
        let last = key.as_bytes()[key.len() - 1];
        if matches!((first, last), (b'\'', b'\'') | (b'"', b'"')) {
            key = &key[1..key.len() - 1];
        }
    }
    key.to_owned()
}

fn unique_sentinel(text: &str) -> String {
    let mut sentinel = "__oxyaml_completion_key__".to_owned();
    while text.contains(&sentinel) {
        sentinel.push('_');
    }
    sentinel
}

fn flow_map_key_context(text: &str, offset: usize) -> bool {
    let offset = offset.min(text.len());
    let bytes = text.as_bytes();
    let mut stack = Vec::new();
    let mut quote = None;
    let mut escaped = false;
    let mut comment = false;
    let mut last_boundary = None;
    for (index, byte) in bytes[..offset].iter().copied().enumerate() {
        if comment {
            if byte == b'\n' {
                comment = false;
            }
            continue;
        }
        if let Some(q) = quote {
            if q == b'"' && byte == b'\\' && !escaped {
                escaped = true;
                continue;
            }
            if byte == q && !escaped {
                quote = None;
            }
            escaped = false;
            continue;
        }
        match byte {
            b'\'' | b'"' => quote = Some(byte),
            b'#' => comment = true,
            b'{' => {
                stack.push((b'{', index));
                last_boundary = Some(index);
            }
            b'[' => stack.push((b'[', index)),
            b'}' if stack.last().is_some_and(|(open, _)| *open == b'{') => {
                stack.pop();
                last_boundary = None;
            }
            b']' if stack.last().is_some_and(|(open, _)| *open == b'[') => {
                stack.pop();
                last_boundary = None;
            }
            b',' if !stack.is_empty() => last_boundary = Some(index),
            _ => {}
        }
    }
    if stack.last().is_none_or(|(open, _)| *open != b'{') {
        return false;
    }
    let Some(boundary) = last_boundary else {
        return false;
    };
    !text[boundary.saturating_add(1)..offset].contains(':')
}

fn flow_has_key_colon(text: &str, offset: usize) -> bool {
    let text = text.get(offset.min(text.len())..).unwrap_or_default();
    let end = text
        .char_indices()
        .find_map(|(index, ch)| matches!(ch, ',' | '}').then_some(index))
        .unwrap_or(text.len());
    text[..end].contains(':')
}

pub(super) fn find_synthetic_object(ast: &Ast, key: &str) -> Option<AstId> {
    ast.ids().find_map(|id| {
        let AstKind::Property {
            key: Some(key_id), ..
        } = ast.node(id).kind
        else {
            return None;
        };
        let AstKind::String(value) = &ast.node(key_id).kind else {
            return None;
        };
        (value.to_lossy().as_ref() == key)
            .then(|| ast.node(id).parent)
            .flatten()
    })
}

pub(super) fn find_object_for_existing_property(ast: &Ast, offset: usize) -> Option<AstId> {
    ast.ids().find_map(|id| {
        let AstKind::Property {
            key: Some(key_id), ..
        } = ast.node(id).kind
        else {
            return None;
        };
        let key_node = ast.node(key_id);
        if usize::from(key_node.offset) > offset || usize::from(key_node.end()) < offset {
            return None;
        }
        ast.node(id)
            .parent
            .filter(|parent| matches!(ast.node(*parent).kind, AstKind::Object { .. }))
    })
}

pub(super) fn find_object_for_blank_position(ast: &Ast, offset: usize) -> Option<AstId> {
    let offset = u32::try_from(offset).ok()?;
    let previous = ast
        .ids()
        .filter(|id| u32::from(ast.node(*id).end()) <= offset)
        .min_by_key(|id| {
            let node = ast.node(*id);
            (
                offset.saturating_sub(u32::from(node.end())),
                u32::from(node.length),
            )
        })?;
    if matches!(ast.node(previous).kind, AstKind::Object { .. }) {
        return Some(previous);
    }
    let mut node = previous;
    while let Some(parent) = ast.node(node).parent {
        if matches!(ast.node(parent).kind, AstKind::Object { .. }) {
            return Some(parent);
        }
        node = parent;
    }
    None
}
