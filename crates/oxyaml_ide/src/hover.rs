//! `textDocument/hover`: port of yls `services/yamlHover.js`.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::Arc;

use indexmap::IndexMap;
use oxyaml_schema::{
    Arena, ResolveError, ResolvedSchema, Schema, SchemaMatch, SchemaRef, Section, Val,
    ValidationOptions, Validator,
};
use oxyaml_syntax::{
    Ast, AstId, AstKind, JsString, Node, NodeKind, ParsedFile, ScalarValue, Source, TextSize,
    YamlDocument, json_stringify, number_to_string,
};

use crate::doc_text::{Document, Range, Text};
use crate::yaml_scalar::{YamlVal, stringify_yaml, to_yaml_string_scalar};

const MAX_MERGE_RECURSION_LEVEL: usize = 10;

/// Settings that control hover (`yaml.hover`, `yaml.hoverAnchor`, `yaml.hoverSchemaSource`,
/// `indentation`, `yaml.disableAdditionalProperties`).
#[derive(Clone, Copy, Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "mirrors the yaml.* hover settings"
)]
pub struct HoverOptions<'a> {
    pub hover: bool,
    pub hover_anchor: bool,
    pub hover_schema_source: bool,
    pub indentation: Option<&'a str>,
    pub disable_additional_properties: bool,
}

impl Default for HoverOptions<'_> {
    fn default() -> Self {
        Self {
            hover: true,
            hover_anchor: true,
            hover_schema_source: true,
            indentation: None,
            disable_additional_properties: false,
        }
    }
}

/// The resolved schema for the hovered YAML document.
#[derive(Clone, Debug)]
pub struct HoverSchema {
    pub outcome: Arc<Result<ResolvedSchema, ResolveError>>,
    /// `schemaHandle.uri` (`schema.schema.url`), used for `Source: [name](url)`.
    pub url: String,
    /// `yamlDocument.uri`.
    pub uri: String,
    pub include_errors_for_sequence: bool,
}

/// LSP `Hover` with `MarkupKind::Markdown` content.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Hover {
    pub contents: String,
    pub range: Range,
}

struct MarkdownEnum {
    value: String,
    description: Option<String>,
}

enum EnumIdx {
    None,
    Zero,
    Index(usize),
    NotFound,
}

/// `YAMLHover.doHover` and `getHover` (`services/yamlHover.js`).
///
/// `resolve_schema` is called only after the document/node/anchor checks pass, with the index of
/// the YAML document containing `position`.
pub fn hover(
    document: Document<'_>,
    file: &ParsedFile,
    position: oxyaml_syntax::LineCol,
    options: HoverOptions<'_>,
    resolve_schema: impl FnOnce(usize) -> Option<HoverSchema>,
) -> Option<Hover> {
    if !options.hover {
        return None;
    }
    let text = Text::new(document);
    let offset = text.offset_at(position);
    let (doc_index, yaml_doc) = match_offset_to_document(offset, file)?;
    get_hover(&text, yaml_doc, doc_index, offset, options, resolve_schema)
}

/// `matchOffsetToDocument` (`utils/arrUtils.js`).
fn match_offset_to_document(offset: usize, file: &ParsedFile) -> Option<(usize, &YamlDocument)> {
    for (idx, doc) in file.documents.iter().enumerate() {
        let start = usize::from(doc.range.start);
        let end = usize::from(doc.range.end);
        if start <= offset && offset <= end {
            return Some((idx, doc));
        }
    }
    if file.documents.len() == 1 {
        return Some((0, &file.documents[0]));
    }
    None
}

fn get_hover(
    text: &Text<'_>,
    doc: &YamlDocument,
    doc_index: usize,
    offset: usize,
    options: HoverOptions<'_>,
    resolve_schema: impl FnOnce(usize) -> Option<HoverSchema>,
) -> Option<Hover> {
    let ast = &doc.ast;
    let offset_size = TextSize::try_from(offset).ok()?;
    let mut node_id = ast.node_from_offset(offset_size, false)?;
    let n = ast.node(node_id);
    let offset_u32 = u32::from(offset_size);
    let start_u32 = u32::from(n.offset);
    let end_u32 = u32::from(n.end());
    if matches!(n.kind, AstKind::Object { .. } | AstKind::Array { .. })
        && offset_u32 > start_u32.saturating_add(1)
        && offset_u32 < end_u32.saturating_sub(1)
    {
        return None;
    }
    let hover_range_node = node_id;

    // use the property description when hovering over an object key
    if matches!(n.kind, AstKind::String(_))
        && let Some(parent_id) = n.parent
        && let AstKind::Property {
            key: Some(k),
            value,
        } = ast.node(parent_id).kind
        && k == node_id
    {
        node_id = value?;
    }

    let hover_range = text.range_of(ast.node(hover_range_node).range());

    if options.hover_anchor
        && let AstKind::Property {
            value: Some(val_id),
            ..
        } = ast.node(node_id).kind
        && matches!(ast.node(val_id).kind, AstKind::Object { .. })
    {
        let sources = doc.sources();
        let resolved = resolve_merge_keys(ast, &sources, val_id, 0);
        let contents = format!("```yaml\n{}\n```", stringify_yaml(&YamlVal::Obj(resolved)));
        return Some(Hover {
            contents,
            range: hover_range,
        });
    }

    let schema_input = resolve_schema(doc_index)?;
    let resolved = schema_input.outcome.as_ref().as_ref().ok()?;
    let selected = resolved.schema.sequence_item(doc_index);
    if (selected.is_none() || schema_input.include_errors_for_sequence)
        && !resolved.errors.is_empty()
    {
        return None;
    }

    // yls `doHover` calls `setKubernetesParserOption(doc.documents, false)`.
    let mut validator = Validator::new(
        &resolved.schema,
        ValidationOptions {
            is_kubernetes: false,
            disable_additional_properties: options.disable_additional_properties,
        },
    )
    .with_root_url(&schema_input.url)
    .with_uri(&schema_input.uri)
    .with_sequence_index(doc_index);

    let focus = ast.node(node_id).offset;
    let matching_schemas = validator.matching_schemas(ast, Some(focus), None, false);

    let root_url = if selected.is_some() {
        match selected {
            Some(Val::Obj(r)) => resolved.schema.node(*r).get_str("url"),
            _ => None,
        }
    } else {
        (!schema_input.url.is_empty()).then_some(schema_input.url.as_str())
    };
    let root_title = match selected {
        Some(Val::Obj(r)) => truthy_string(&resolved.schema, *r, "title"),
        None => match resolved.schema.root_section() {
            Some(Section::Schema(r)) => truthy_string(&resolved.schema, r, "title"),
            _ => None,
        },
        _ => None,
    };

    let collected = collect_schema_hover(
        ast,
        node_id,
        &resolved.schema,
        &matching_schemas,
        options.indentation,
    );
    let contents = format_hover_markdown(collected, root_url, root_title.as_deref(), options);

    Some(Hover {
        contents,
        range: hover_range,
    })
}

struct CollectedHover {
    title: Option<String>,
    markdown_description: Option<String>,
    markdown_examples: Vec<String>,
    markdown_enums: Vec<MarkdownEnum>,
    enum_idx: EnumIdx,
}

fn collect_schema_hover(
    ast: &Ast,
    node_id: AstId,
    schema: &Schema,
    matching_schemas: &[SchemaMatch],
    indentation: Option<&str>,
) -> CollectedHover {
    let value_of_prop = match ast.node(node_id).kind {
        AstKind::Property { value, .. } => value,
        _ => None,
    };
    let arena = schema.arena();

    let mut title: Option<String> = None;
    let mut markdown_description: Option<String> = None;
    let mut markdown_examples: Vec<String> = Vec::new();
    let mut markdown_enums: Vec<MarkdownEnum> = Vec::new();
    let mut enum_idx = EnumIdx::None;

    for m in matching_schemas {
        let node_matches = m.node == node_id || value_of_prop.is_some_and(|v| v == m.node);
        let Some(s_ref) = m.schema else {
            continue;
        };
        if !node_matches || m.inverted {
            continue;
        }
        let s_node = schema.node(s_ref);

        if title.as_deref().is_none_or(str::is_empty) {
            title = truthy_string(schema, s_ref, "title").or_else(|| {
                m.closest_title
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            });
        }
        if markdown_description.as_deref().is_none_or(str::is_empty) {
            markdown_description =
                truthy_string(schema, s_ref, "markdownDescription").or_else(|| {
                    to_markdown(
                        truthy_string(schema, s_ref, "description").as_deref(),
                        indentation,
                    )
                });
        }

        if let Some(Val::Arr(enum_arr)) = s_node.get("enum") {
            let enum_items = arena.arr(*enum_arr);
            enum_idx = match enum_index_of(enum_items, ast, node_id) {
                Some(0) => EnumIdx::Zero,
                Some(i) => EnumIdx::Index(i),
                None => EnumIdx::NotFound,
            };

            let descs: Vec<Option<String>> =
                if let Some(Val::Arr(md_descs)) = s_node.get("markdownEnumDescriptions") {
                    arena
                        .arr(*md_descs)
                        .iter()
                        .map(|v| truthy_val_string(arena, v))
                        .collect()
                } else if let Some(Val::Arr(plain_descs)) = s_node.get("enumDescriptions") {
                    arena
                        .arr(*plain_descs)
                        .iter()
                        .map(|v| to_markdown(truthy_val_string(arena, v).as_deref(), indentation))
                        .collect()
                } else {
                    Vec::new()
                };

            for (idx, enum_val) in enum_items.iter().enumerate() {
                let formatted = match enum_val {
                    Val::Str(s) => to_yaml_string_scalar(s, false),
                    other => json_stringify_arena(arena, other),
                };
                let desc = descs.get(idx).and_then(Clone::clone);
                if let Some(existing) = markdown_enums.iter_mut().find(|me| me.value == formatted) {
                    if existing.description.as_deref().is_none_or(str::is_empty) {
                        existing.description = desc;
                    }
                } else {
                    markdown_enums.push(MarkdownEnum {
                        value: formatted,
                        description: desc,
                    });
                }
            }
        }

        if let Some(Val::Arr(any_of_arr)) = s_node.get("anyOf")
            && is_all_schemas_matched(node_id, matching_schemas, m, schema, *any_of_arr)
        {
            let (joined_title, joined_desc) =
                join_any_of(schema, s_ref, m, *any_of_arr, indentation);
            title = (!joined_title.is_empty()).then_some(joined_title);
            markdown_description = (!joined_desc.is_empty()).then_some(joined_desc);
        }

        if let Some(Val::Arr(examples_arr)) = s_node.get("examples") {
            for example in arena.arr(*examples_arr) {
                markdown_examples.push(stringify_yaml(&YamlVal::from_schema(arena, example)));
            }
        }
    }

    CollectedHover {
        title,
        markdown_description,
        markdown_examples,
        markdown_enums,
        enum_idx,
    }
}

fn join_any_of(
    schema: &Schema,
    s_ref: SchemaRef,
    m: &SchemaMatch,
    any_of_arr: oxyaml_schema::ArrRef,
    indentation: Option<&str>,
) -> (String, String) {
    let mut joined_title = String::new();
    let mut joined_desc =
        truthy_string(schema, s_ref, "description").map_or_else(String::new, |d| format!("{d}\n"));
    let children = schema.items(any_of_arr);
    for (idx, child_val) in children.iter().enumerate() {
        let child_title = match child_val {
            Val::Obj(r) => truthy_string(schema, *r, "title"),
            _ => None,
        }
        .or_else(|| {
            m.closest_title
                .as_deref()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
        .unwrap_or_default();
        let child_desc = match child_val {
            Val::Obj(r) => truthy_string(schema, *r, "markdownDescription").or_else(|| {
                to_markdown(
                    truthy_string(schema, *r, "description").as_deref(),
                    indentation,
                )
            }),
            _ => None,
        }
        .unwrap_or_default();
        joined_title.push_str(&child_title);
        joined_desc.push_str(&child_desc);
        if idx + 1 != children.len() {
            joined_title.push_str(" || ");
            joined_desc.push_str(" || ");
        }
    }
    (remove_pipe(&joined_title), remove_pipe(&joined_desc))
}

fn format_hover_markdown(
    mut collected: CollectedHover,
    root_url: Option<&str>,
    root_title: Option<&str>,
    options: HoverOptions<'_>,
) -> String {
    let mut result = String::new();
    if let Some(t) = collected.title.as_deref().filter(|s| !s.is_empty())
        && let Some(md) = to_markdown(Some(t), options.indentation)
    {
        result = format!("#### {md}");
    }
    if let Some(desc) = collected
        .markdown_description
        .as_deref()
        .filter(|s| !s.is_empty())
    {
        ensure_line_break(&mut result);
        result.push_str(desc);
    }
    if !collected.markdown_enums.is_empty() {
        ensure_line_break(&mut result);
        result.push_str("Allowed Values:\n\n");
        match collected.enum_idx {
            EnumIdx::Index(idx) if idx < collected.markdown_enums.len() => {
                let item = collected.markdown_enums.remove(idx);
                collected.markdown_enums.insert(0, item);
            }
            EnumIdx::NotFound => {
                if let Some(last) = collected.markdown_enums.pop() {
                    collected.markdown_enums.insert(0, last);
                }
            }
            EnumIdx::None | EnumIdx::Zero | EnumIdx::Index(_) => {}
        }
        for me in &collected.markdown_enums {
            let code = to_markdown_code_block(&me.value);
            if let Some(desc) = me.description.as_deref().filter(|s| !s.is_empty()) {
                let _ = writeln!(result, "* `{code}`: {desc}");
            } else {
                let _ = writeln!(result, "* `{code}`");
            }
        }
    }
    for example in &collected.markdown_examples {
        ensure_line_break(&mut result);
        result.push_str("Example:\n\n");
        let _ = writeln!(result, "```yaml\n{example}```");
    }
    if !result.is_empty()
        && let Some(url) = root_url
        && options.hover_schema_source
    {
        ensure_line_break(&mut result);
        let name = schema_name(Some(url), root_title);
        let _ = write!(result, "Source: [{name}]({url})");
    }
    result
}

fn truthy_string(schema: &Schema, r: SchemaRef, key: &str) -> Option<String> {
    let val = schema.node(r).get(key)?;
    truthy_val_string(schema.arena(), val)
}

fn truthy_val_string(arena: &Arena, val: &Val) -> Option<String> {
    if !val.truthy() {
        return None;
    }
    Some(match val {
        Val::Str(s) => s.to_string(),
        Val::Bool(b) => b.to_string(),
        Val::Num(n) => n.as_f64().map_or_else(|| n.to_string(), number_to_string),
        Val::Null => "null".to_owned(),
        Val::Obj(_) => "[object Object]".to_owned(),
        Val::Arr(a) => arena
            .arr(*a)
            .iter()
            .map(|x| match x {
                Val::Null => String::new(),
                other => truthy_val_string(arena, other).unwrap_or_default(),
            })
            .collect::<Vec<_>>()
            .join(","),
    })
}

fn enum_index_of(items: &[Val], ast: &Ast, node_id: AstId) -> Option<usize> {
    let node = ast.node(node_id);
    items.iter().position(|item| match (&node.kind, item) {
        (AstKind::Null, Val::Null) => true,
        (AstKind::Boolean { value: a, .. }, Val::Bool(b)) => a == b,
        (AstKind::Number { value: a, .. }, Val::Num(b)) => b.as_f64() == Some(*a),
        (AstKind::String(JsString::Valid(a)), Val::Str(b)) => a.as_str() == &**b,
        _ => false,
    })
}

fn json_stringify_arena(arena: &Arena, val: &Val) -> String {
    match val {
        Val::Null => "null".to_owned(),
        Val::Bool(b) => if *b { "true" } else { "false" }.to_owned(),
        Val::Num(n) => n.as_f64().map_or_else(
            || "null".to_owned(),
            |f| {
                if f.is_finite() {
                    number_to_string(f)
                } else {
                    "null".to_owned()
                }
            },
        ),
        Val::Str(s) => json_stringify(s),
        Val::Arr(a) => {
            let parts: Vec<String> = arena
                .arr(*a)
                .iter()
                .map(|x| json_stringify_arena(arena, x))
                .collect();
            format!("[{}]", parts.join(","))
        }
        Val::Obj(o) => {
            let parts: Vec<String> = arena
                .js_keys(*o)
                .into_iter()
                .filter_map(|k| {
                    arena.obj(*o).get(&k).map(|v| {
                        format!("{}:{}", json_stringify(&k), json_stringify_arena(arena, v))
                    })
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
    }
}

fn remove_pipe(value: &str) -> String {
    let trimmed = value.trim_end_matches(|c: char| c.is_whitespace());
    if let Some(before) = trimmed.strip_suffix("||")
        && before.ends_with(|c: char| c.is_whitespace())
    {
        return before[..before.len() - before.chars().next_back().map_or(0, char::len_utf8)]
            .to_owned();
    }
    value.to_owned()
}

fn ensure_line_break(content: &mut String) {
    if content.is_empty() {
        return;
    }
    if !content.ends_with('\n') {
        content.push('\n');
    }
    content.push('\n');
}

fn schema_name(url: Option<&str>, title: Option<&str>) -> String {
    if let Some(url_str) = url.filter(|s| !s.is_empty()) {
        let path_part = if let Ok(parsed) = url::Url::parse(url_str) {
            oxyaml_syntax::decode_uri_component(parsed.path())
                .unwrap_or_else(|()| parsed.path().to_owned())
        } else {
            url_str.to_owned()
        };
        let trimmed = path_part.trim_end_matches('/');
        if path_part == "/" || trimmed.is_empty() {
            return String::new();
        }
        return trimmed.rsplit('/').next().unwrap_or(trimmed).to_owned();
    }
    title
        .filter(|s| !s.is_empty())
        .unwrap_or("JSON Schema")
        .to_owned()
}

fn to_markdown_code_block(content: &str) -> String {
    if content.contains('`') {
        format!("`` {content} ``")
    } else {
        content.to_owned()
    }
}

fn to_markdown(plain: Option<&str>, indentation: Option<&str>) -> Option<String> {
    let plain = plain.filter(|s| !s.is_empty())?;
    let chars: Vec<char> = plain.chars().collect();
    let mut paragraphs = String::with_capacity(plain.len());
    let mut i = 0;
    while i < chars.len() {
        let c0 = chars[i];
        if c0 != '\n' && c0 != '\r' {
            if chars.get(i + 1) == Some(&'\n')
                && let Some(&c2) = chars.get(i + 2)
                && c2 != '\n'
                && c2 != '\r'
            {
                paragraphs.push(c0);
                paragraphs.push_str("\n\n");
                paragraphs.push(c2);
                i += 3;
                continue;
            }
            if chars.get(i + 1) == Some(&'\r')
                && chars.get(i + 2) == Some(&'\n')
                && let Some(&c3) = chars.get(i + 3)
                && c3 != '\n'
                && c3 != '\r'
            {
                paragraphs.push(c0);
                paragraphs.push_str("\n\n");
                paragraphs.push(c3);
                i += 4;
                continue;
            }
        }
        paragraphs.push(c0);
        i += 1;
    }

    let mut escaped = String::with_capacity(paragraphs.len());
    for ch in paragraphs.chars() {
        if matches!(
            ch,
            '\\' | '`' | '*' | '_' | '{' | '}' | '[' | ']' | '#' | '+' | '!'
        ) {
            escaped.push('\\');
        }
        escaped.push(ch);
    }

    if let Some(indent) = indentation
        && !indent.is_empty()
    {
        escaped = escaped.replace(&" ".repeat(indent.len()), "&emsp;");
    }

    Some(escaped)
}

fn is_all_schemas_matched(
    node: AstId,
    matching_schemas: &[SchemaMatch],
    parent_match: &SchemaMatch,
    schema: &Schema,
    any_of: oxyaml_schema::ArrRef,
) -> bool {
    let children = schema.items(any_of);
    let mut count = 0usize;
    for match_schema in matching_schemas {
        if node == match_schema.node && match_schema.identity != parent_match.identity {
            let match_node = match_schema.schema.map(|r| schema.node(r));
            let m_title = match_node.as_ref().and_then(|n| n.get("title"));
            let m_desc = match_node.as_ref().and_then(|n| n.get("description"));
            let m_props = match_node.as_ref().and_then(|n| n.get("properties"));
            for child in children {
                let child_node = match child {
                    Val::Obj(r) => Some(schema.node(*r)),
                    _ => None,
                };
                let c_title = child_node.as_ref().and_then(|n| n.get("title"));
                let c_desc = child_node.as_ref().and_then(|n| n.get("description"));
                let c_props = child_node.as_ref().and_then(|n| n.get("properties"));
                if m_title == c_title && m_desc == c_desc && m_props == c_props {
                    count += 1;
                }
            }
        }
    }
    count == children.len()
}

fn resolve_merge_keys(
    ast: &Ast,
    sources: &[Source<'_>],
    object_id: AstId,
    recursion_level: usize,
) -> IndexMap<String, YamlVal> {
    let mut result = IndexMap::new();
    let AstKind::Object { properties } = &ast.node(object_id).kind else {
        return result;
    };
    let mut unprocessed: VecDeque<AstId> = properties.iter().copied().collect();
    while let Some(prop_id) = unprocessed.pop_front() {
        let AstKind::Property {
            key: Some(key_id),
            value,
        } = ast.node(prop_id).kind
        else {
            continue;
        };
        let key = ast
            .node(key_id)
            .kind
            .js_value()
            .map_or_else(String::new, |v| v.to_js_string());
        if key == "<<"
            && let Some(val_id) = value
        {
            if let YamlVal::Obj(merged) =
                resolve_merge_value(ast, sources, val_id, recursion_level + 1)
            {
                for (mk, mv) in merged {
                    result.insert(mk, mv);
                }
            }
        } else {
            let val = match value {
                Some(v) => ast_node_to_value(ast, sources, v, recursion_level),
                None => YamlVal::Null,
            };
            result.insert(key, val);
        }
    }
    result
}

fn resolve_merge_value(
    ast: &Ast,
    sources: &[Source<'_>],
    node_id: AstId,
    recursion_level: usize,
) -> YamlVal {
    if recursion_level >= MAX_MERGE_RECURSION_LEVEL {
        let parent_value = ast
            .node(node_id)
            .parent
            .and_then(|p| sources.get(ast.node(p).source.index()))
            .and_then(|src| match src {
                Source::Pair(pair) => pair.value.as_ref(),
                Source::Node(_) => None,
            })
            .map_or_else(
                || "undefined".to_owned(),
                |n| match &n.kind {
                    NodeKind::Alias(a) => format!("*{}", a.source),
                    NodeKind::Scalar(s) => s.value.js_value().to_js_string(),
                    _ => "[object Object]".to_owned(),
                },
            );
        let mut map = IndexMap::new();
        map.insert(
            "<<".to_owned(),
            YamlVal::Str(format!("{parent_value} (recursion limit reached)")),
        );
        return YamlVal::Obj(map);
    }
    if matches!(ast.node(node_id).kind, AstKind::Object { .. }) {
        return YamlVal::Obj(resolve_merge_keys(ast, sources, node_id, recursion_level));
    }
    ast_node_to_value(ast, sources, node_id, recursion_level)
}

fn ast_node_to_value(
    ast: &Ast,
    sources: &[Source<'_>],
    node_id: AstId,
    recursion_level: usize,
) -> YamlVal {
    match &ast.node(node_id).kind {
        AstKind::Object { .. } => {
            YamlVal::Obj(resolve_merge_keys(ast, sources, node_id, recursion_level))
        }
        AstKind::Array { items } => YamlVal::Arr(
            items
                .iter()
                .map(|c| ast_node_to_value(ast, sources, *c, recursion_level))
                .collect(),
        ),
        AstKind::String(s) => YamlVal::Str(s.to_lossy().into_owned()),
        AstKind::Number { value, .. } => YamlVal::Num(*value),
        AstKind::Boolean { value, .. } => YamlVal::Bool(*value),
        AstKind::Null => YamlVal::Null,
        AstKind::Property { .. } => sources
            .get(ast.node(node_id).source.index())
            .and_then(|src| match src {
                Source::Node(n) => Some(node_to_value(n)),
                Source::Pair(_) => None,
            })
            .unwrap_or(YamlVal::Null),
    }
}

fn node_to_value(node: &Node) -> YamlVal {
    match &node.kind {
        NodeKind::Alias(a) => YamlVal::Str(a.source.clone()),
        NodeKind::Map(m) => {
            let mut map = IndexMap::new();
            for pair in &m.items {
                if let Some(v) = &pair.value
                    && let YamlVal::Str(k) = node_to_value(&pair.key)
                {
                    map.insert(k, node_to_value(v));
                }
            }
            YamlVal::Obj(map)
        }
        NodeKind::PairSeq(s) => {
            let mut map = IndexMap::new();
            for pair in &s.items {
                if let Some(v) = &pair.value
                    && let YamlVal::Str(k) = node_to_value(&pair.key)
                {
                    map.insert(k, node_to_value(v));
                }
            }
            YamlVal::Obj(map)
        }
        NodeKind::Seq(s) => YamlVal::Arr(s.items.iter().map(node_to_value).collect()),
        NodeKind::Scalar(s) => match &s.value {
            ScalarValue::Null | ScalarValue::Undefined | ScalarValue::MergeKey => YamlVal::Null,
            ScalarValue::Bool(b) => YamlVal::Bool(*b),
            ScalarValue::Number(n) => YamlVal::Num(*n),
            ScalarValue::String(text) => YamlVal::Str(text.clone()),
            ScalarValue::LoneSurrogateString(u) => YamlVal::Str(String::from_utf16_lossy(u)),
            ScalarValue::Binary(b) => YamlVal::Str(String::from_utf8_lossy(b).into_owned()),
            ScalarValue::Timestamp(ms) => YamlVal::Num(*ms),
        },
    }
}
