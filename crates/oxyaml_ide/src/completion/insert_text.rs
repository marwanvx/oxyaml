//! Builders for the property and parent-object insert text in yls `yamlCompletion.js`.

use std::fmt::Write as _;

use oxyaml_schema::{Schema, SchemaRef, Val};
use oxyaml_syntax::number_to_string;

use crate::yaml_scalar::to_yaml_string_scalar;

pub(super) struct InsertText {
    pub(super) text: String,
    pub(super) next_index: usize,
}

#[derive(Clone, Copy)]
pub(super) struct InsertOptions<'a> {
    pub(super) indentation: &'a str,
    pub(super) single_quote: bool,
    pub(super) disable_default_properties: bool,
}

#[allow(
    clippy::too_many_lines,
    reason = "keeps the oracle's insertion rules in order"
)]
pub(super) fn get_insert_text_for_property(
    schema: &Schema,
    key: &str,
    property: Option<SchemaRef>,
    separator_after: &str,
    indent: &str,
    is_required: bool,
    options: InsertOptions<'_>,
) -> String {
    let property_text = snippet_escape(&to_yaml_string_scalar(key, options.single_quote));
    let result_text = format!("{property_text}:");
    let has_required_default = property
        .is_some_and(|property| is_required && schema.node(property).get("default").is_some());
    let mut value: Option<String> = None;
    let mut proposal_count = 0_usize;
    if let Some(property) = property {
        let property_node = schema.node(property);
        let schema_type = schema_type(schema, property);
        if let Some(Val::Arr(snippets)) = property_node.get("defaultSnippets") {
            let snippets = schema.items(*snippets);
            if snippets.len() == 1
                && let Val::Obj(snippet) = &snippets[0]
                && let Some(body) = schema.node(*snippet).get("body")
            {
                let snippet_type = schema
                    .node(*snippet)
                    .get_str("type")
                    .or(schema_type.as_deref());
                let mut insert_text = get_insert_text_for_snippet_value(
                    schema,
                    body,
                    options.indentation,
                    snippet_type == Some("array"),
                );
                if !matches!(insert_text.chars().next(), Some(' ' | '\n')) {
                    insert_text.insert(0, ' ');
                }
                value = Some(insert_text);
            }
            proposal_count = proposal_count.saturating_add(snippets.len());
        }
        if let Some(Val::Arr(enums)) = property_node.get("enum") {
            let values = schema.items(*enums);
            if values.len() == 1 && value.is_none() {
                value = Some(format!(
                    " {}",
                    get_insert_text_for_guessed_value(
                        schema,
                        &values[0],
                        schema_type.as_deref(),
                        options
                    )
                ));
            }
            proposal_count = proposal_count.saturating_add(values.len());
        }
        if let Some(constant) = property_node.get("const") {
            if value.is_none() {
                value = Some(format!(
                    " {}",
                    plain_snippet_value(get_insert_text_for_guessed_value(
                        schema,
                        constant,
                        schema_type.as_deref(),
                        options,
                    ))
                ));
            }
            proposal_count = proposal_count.saturating_add(1);
        }
        if let Some(default) = property_node.get("default") {
            if value.is_none() || has_required_default {
                let guessed = get_insert_text_for_guessed_value(
                    schema,
                    default,
                    schema_type.as_deref(),
                    options,
                );
                value = Some(format!(
                    " {}",
                    if has_required_default {
                        plain_snippet_value(guessed)
                    } else {
                        guessed
                    }
                ));
            }
            proposal_count = proposal_count.saturating_add(1);
        }
        if let Some(Val::Arr(examples)) = property_node.get("examples") {
            let examples = schema.items(*examples);
            if value.is_none()
                && let Some(example) = examples.first()
            {
                value = Some(format!(
                    " {}",
                    get_insert_text_for_guessed_value(
                        schema,
                        example,
                        schema_type.as_deref(),
                        options,
                    )
                ));
            }
            proposal_count = proposal_count.saturating_add(examples.len());
        }
        if property_node.get("properties").is_some() {
            return format!(
                "{result_text}\n{}",
                get_insert_text_for_object(
                    schema,
                    property,
                    separator_after,
                    indent,
                    1,
                    options,
                    0
                )
                .text
            );
        }
        if let Some(items) = property_node.get("items") {
            if matches!(schema_type.as_deref(), Some("array"))
                && let Some(Val::Arr(default)) = property_node.get("default")
            {
                if schema.items(*default).is_empty() {
                    return format!("{result_text} []{separator_after}");
                }
                let mut insert_index = 1;
                let insert_text = get_insert_template_for_value(
                    schema,
                    &Val::Arr(*default),
                    indent,
                    &mut insert_index,
                    options,
                    separator_after,
                );
                return format!("{result_text}{}", insert_text.trim_end());
            }
            let item_text =
                get_insert_text_for_array(schema, items, separator_after, 1, indent, options, 0);
            return format!("{result_text}\n{indent}- {}", item_text.text);
        }
        if proposal_count == 0 {
            value = Some(match schema_type.as_deref() {
                Some("boolean" | "string" | "anyOf") => " $1".to_owned(),
                Some("object") => format!("\n{indent}"),
                Some("array") => format!("\n{indent}- "),
                Some("number" | "integer") => " ${1:0}".to_owned(),
                Some("null") => " ${1:null}".to_owned(),
                _ => return property_text,
            });
        }
    }
    if value.is_none() || (proposal_count > 1 && !has_required_default) {
        value = Some(" $1".to_owned());
    }
    format!(
        "{result_text}{}{separator_after}",
        value.unwrap_or_default()
    )
}

#[allow(
    clippy::too_many_lines,
    reason = "keeps the oracle's skeleton rules in order"
)]
fn get_insert_text_for_object(
    schema: &Schema,
    object: SchemaRef,
    separator_after: &str,
    indent: &str,
    mut insert_index: usize,
    options: InsertOptions<'_>,
    depth: usize,
) -> InsertText {
    if depth >= oxyaml_syntax::MAX_DEPTH {
        return InsertText {
            text: String::new(),
            next_index: insert_index,
        };
    }
    let object_node = schema.node(object);
    let Some(Val::Obj(properties)) = object_node.get("properties") else {
        return InsertText {
            text: format!("{indent}${insert_index}\n"),
            next_index: insert_index.saturating_add(1),
        };
    };
    let required = string_array(schema, object_node.get("required"));
    let property_keys = schema.node(*properties).keys();
    let mut text = String::new();
    for key in property_keys {
        let Some(Val::Obj(property)) = schema.node(*properties).get(&key) else {
            continue;
        };
        let property_node = schema.node(*property);
        let schema_type = schema_type(schema, *property);
        if required.iter().any(|name| name == key.as_ref()) {
            match schema_type.as_deref() {
                Some("boolean" | "string" | "number" | "integer" | "anyOf") => {
                    let value = property_node
                        .get("default")
                        .or_else(|| property_node.get("const"));
                    if let Some(value) = value {
                        let value = if schema_type.as_deref() == Some("string") {
                            value_as_text(schema, value, false)
                        } else {
                            val_as_scalar_text(value).unwrap_or_default()
                        };
                        let _ = writeln!(text, "{indent}{key}: ${{{insert_index}:{value}}}");
                    } else {
                        let _ = writeln!(text, "{indent}{key}: ${insert_index}");
                    }
                    insert_index = insert_index.saturating_add(1);
                }
                Some("array") => {
                    let items = property_node.get("items");
                    let array = get_insert_text_for_array(
                        schema,
                        items.unwrap_or(&Val::Null),
                        separator_after,
                        insert_index,
                        indent,
                        options,
                        depth + 1,
                    );
                    let mut array_text = array.text;
                    if array_text.contains('\n') {
                        let pieces: Vec<&str> = array_text.split('\n').collect();
                        array_text = pieces
                            .iter()
                            .enumerate()
                            .map(|(index, line)| {
                                if index == 0 {
                                    (*line).to_owned()
                                } else {
                                    format!("  {line}")
                                }
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                    }
                    let _ = writeln!(
                        text,
                        "{indent}{key}:\n{indent}{}- {array_text}",
                        options.indentation
                    );
                    insert_index = array.next_index;
                }
                Some("object") => {
                    let nested = get_insert_text_for_object(
                        schema,
                        *property,
                        separator_after,
                        &format!("{indent}{}", options.indentation),
                        insert_index,
                        options,
                        depth + 1,
                    );
                    let _ = writeln!(text, "{indent}{key}:\n{}", nested.text);
                    insert_index = nested.next_index;
                }
                _ => {}
            }
        } else if !options.disable_default_properties
            && let Some(default) = property_node.get("default")
        {
            match schema_type.as_deref() {
                Some("boolean" | "number" | "integer") => {
                    let name = if key.as_ref() == "null" {
                        to_yaml_string_scalar(&key, options.single_quote)
                    } else {
                        key.to_string()
                    };
                    let value = val_as_scalar_text(default).unwrap_or_default();
                    let _ = writeln!(text, "{indent}{name}: ${{{insert_index}:{value}}}");
                    insert_index = insert_index.saturating_add(1);
                }
                Some("string") => {
                    let value = value_as_text(schema, default, false);
                    let _ = writeln!(text, "{indent}{key}: ${{{insert_index}:{value}}}");
                    insert_index = insert_index.saturating_add(1);
                }
                _ => {}
            }
        }
    }
    if text.trim().is_empty() {
        text = format!("{indent}${insert_index}\n");
        insert_index = insert_index.saturating_add(1);
    }
    text.truncate(text.trim_end().len());
    text.push_str(separator_after);
    InsertText {
        text,
        next_index: insert_index,
    }
}

fn get_insert_text_for_array(
    schema: &Schema,
    item: &Val,
    separator_after: &str,
    mut insert_index: usize,
    indent: &str,
    options: InsertOptions<'_>,
    depth: usize,
) -> InsertText {
    if matches!(item, Val::Null) {
        return InsertText {
            text: format!("${insert_index}"),
            next_index: insert_index.saturating_add(1),
        };
    }
    let Some(item) = schema.as_section(item).and_then(|section| match section {
        oxyaml_schema::Section::Schema(schema) => Some(schema),
        oxyaml_schema::Section::Always | oxyaml_schema::Section::Never => None,
    }) else {
        return InsertText {
            text: String::new(),
            next_index: insert_index,
        };
    };
    let item_node = schema.node(item);
    let item_type = schema_type(schema, item);
    if let Some(default) = item_node.get("default") {
        return InsertText {
            text: get_insert_text_for_guessed_value(schema, default, item_type.as_deref(), options)
                + separator_after,
            next_index: insert_index,
        };
    }
    let text = match item_node.get_str("type") {
        Some("boolean") => {
            let text = format!("${{{insert_index}:false}}");
            insert_index = insert_index.saturating_add(1);
            text
        }
        Some("number" | "integer") => {
            let text = format!("${{{insert_index}:0}}");
            insert_index = insert_index.saturating_add(1);
            text
        }
        Some("string") => {
            let text = format!("${{{insert_index}}}");
            insert_index = insert_index.saturating_add(1);
            text
        }
        Some("object") => {
            let nested = get_insert_text_for_object(
                schema,
                item,
                separator_after,
                &format!("{indent}  "),
                insert_index,
                options,
                depth + 1,
            );
            insert_index = nested.next_index;
            nested.text.trim_start().to_owned()
        }
        _ => String::new(),
    };
    InsertText {
        text,
        next_index: insert_index,
    }
}

fn get_insert_text_for_guessed_value(
    schema: &Schema,
    value: &Val,
    type_name: Option<&str>,
    options: InsertOptions<'_>,
) -> String {
    match value {
        Val::Null => "${1:null}".to_owned(),
        Val::Str(value) => {
            let value = if matches!(type_name, Some("number" | "integer")) {
                value.to_string()
            } else {
                to_yaml_string_scalar(value, false)
            };
            format!("${{1:{}}}", snippet_escape(&value))
        }
        Val::Bool(value) => format!("${{1:{value}}}"),
        Val::Num(value) => format!("${{1:{}}}", number_as_text(value)),
        Val::Obj(_) | Val::Arr(_) => {
            let mut index = 1;
            get_insert_template_for_value(
                schema,
                value,
                options.indentation,
                &mut index,
                options,
                "",
            )
        }
    }
}

fn get_insert_template_for_value(
    schema: &Schema,
    value: &Val,
    indent: &str,
    index: &mut usize,
    options: InsertOptions<'_>,
    separator_after: &str,
) -> String {
    match value {
        Val::Arr(values) => {
            let mut text = String::from("\n");
            for value in schema.items(*values) {
                let slot = *index;
                *index = index.saturating_add(1);
                let value = match value {
                    Val::Obj(_) => "[object Object]".to_owned(),
                    Val::Arr(_) => String::new(),
                    _ => val_as_scalar_text(value).unwrap_or_default(),
                };
                let _ = writeln!(text, "{indent}- ${{{slot}:{value}}}");
            }
            text
        }
        Val::Obj(object) => {
            let mut text = String::from("\n");
            for key in schema.node(*object).keys() {
                let Some(value) = schema.node(*object).get(&key) else {
                    continue;
                };
                let key_slot = *index;
                *index = index.saturating_add(1);
                let _ = write!(text, "{indent}${{{key_slot}:{key}}}:");
                if matches!(value, Val::Null) {
                    text.push('\n');
                } else if matches!(value, Val::Obj(_) | Val::Arr(_)) {
                    text.push_str(&get_insert_template_for_value(
                        schema,
                        value,
                        &format!("{indent}{}", options.indentation),
                        index,
                        options,
                        separator_after,
                    ));
                } else {
                    let value = val_as_scalar_text(value).unwrap_or_default();
                    let value = snippet_escape(&format!("{value}{separator_after}"));
                    let value_slot = *index;
                    *index = index.saturating_add(1);
                    let _ = writeln!(text, " ${{{value_slot}:{value}}}");
                }
            }
            text
        }
        _ => snippet_escape(&format!(
            "{}{separator_after}",
            val_as_scalar_text(value).unwrap_or_default()
        )),
    }
}

fn get_insert_text_for_snippet_value(
    schema: &Schema,
    value: &Val,
    indentation: &str,
    array_root: bool,
) -> String {
    stringify_snippet_value(
        schema,
        value,
        "",
        1,
        indentation,
        true,
        false,
        false,
        array_root,
        0,
    )
}

#[allow(clippy::too_many_arguments)]
#[allow(
    clippy::too_many_lines,
    clippy::fn_params_excessive_bools,
    reason = "mirrors the oracle's stringifyObject options"
)]
fn stringify_snippet_value(
    schema: &Schema,
    value: &Val,
    indent: &str,
    depth: usize,
    indentation: &str,
    new_line_first: bool,
    indent_first_object: bool,
    should_indent_with_tab: bool,
    array_root: bool,
    consecutive_arrays: usize,
) -> String {
    let new_indent = if (depth == 0 && should_indent_with_tab) || depth > 0 {
        format!("{indent}{indentation}")
    } else {
        String::new()
    };
    match value {
        Val::Arr(values) if array_root => {
            let entries = schema
                .items(*values)
                .iter()
                .enumerate()
                .map(|(index, value)| {
                    let key = if index == 0 {
                        format!("- {index}")
                    } else {
                        format!("  {index}")
                    };
                    (key, value)
                })
                .collect::<Vec<_>>();
            stringify_snippet_entries(
                schema,
                entries,
                indent,
                depth,
                &new_indent,
                indentation,
                new_line_first,
                indent_first_object,
                should_indent_with_tab,
                consecutive_arrays,
            )
        }
        Val::Arr(values) => {
            let values = schema.items(*values);
            if values.is_empty() {
                return String::new();
            }
            let mut result = String::new();
            for value in values {
                match value {
                    Val::Obj(object) => {
                        let prefix = "- ".repeat(consecutive_arrays + 1);
                        let entries = object_entries(schema, *object)
                            .into_iter()
                            .enumerate()
                            .map(|(index, (key, value))| {
                                let prefix = if index == 0 {
                                    prefix.clone()
                                } else {
                                    "  ".repeat(consecutive_arrays + 1)
                                };
                                (format!("{prefix}{key}"), value)
                            })
                            .collect::<Vec<_>>();
                        result.push_str(&stringify_snippet_entries(
                            schema,
                            entries,
                            indent,
                            depth.saturating_add(1),
                            &format!("{indent}{indentation}"),
                            indentation,
                            new_line_first,
                            indent_first_object,
                            should_indent_with_tab,
                            consecutive_arrays.saturating_add(1),
                        ));
                    }
                    Val::Arr(_) => result.push_str(&stringify_snippet_value(
                        schema,
                        value,
                        indent,
                        depth.saturating_add(1),
                        indentation,
                        new_line_first,
                        indent_first_object,
                        should_indent_with_tab,
                        false,
                        consecutive_arrays.saturating_add(1),
                    )),
                    _ => {
                        let _ = write!(result, "\n{new_indent}- {}", snippet_literal(value));
                    }
                }
            }
            result
        }
        Val::Obj(object) => stringify_snippet_entries(
            schema,
            if array_root {
                object_entries(schema, *object)
                    .into_iter()
                    .enumerate()
                    .map(|(index, (key, value))| {
                        let key = if index == 0 && !key.starts_with('-') {
                            format!("- {key}")
                        } else {
                            format!("  {key}")
                        };
                        (key, value)
                    })
                    .collect()
            } else {
                object_entries(schema, *object)
            },
            indent,
            depth,
            &new_indent,
            indentation,
            new_line_first,
            indent_first_object,
            should_indent_with_tab,
            consecutive_arrays,
        ),
        _ => snippet_literal(value),
    }
}

#[allow(clippy::too_many_arguments)]
fn stringify_snippet_entries<'a>(
    schema: &'a Schema,
    entries: Vec<(String, &'a Val)>,
    indent: &str,
    depth: usize,
    new_indent: &str,
    indentation: &str,
    new_line_first: bool,
    indent_first_object: bool,
    should_indent_with_tab: bool,
    consecutive_arrays: usize,
) -> String {
    if entries.is_empty() {
        return String::new();
    }
    let mut result = if (depth == 0 && new_line_first) || depth > 0 {
        String::from("\n")
    } else {
        String::new()
    };
    let mut is_first = true;
    for (key, value) in entries {
        let is_object = matches!(value, Val::Obj(_) | Val::Arr(_) | Val::Null);
        let colon = if is_object { ":" } else { ": " };
        let array_compensation = if is_object
            && (key.chars().next().is_some_and(char::is_whitespace) || key.starts_with('-'))
        {
            indentation
        } else {
            ""
        };
        let object_indent = format!("{new_indent}{array_compensation}");
        let line_break = if is_first { "" } else { "\n" };
        if depth == 0 && is_first && !indent_first_object {
            let _ = write!(result, "{line_break}{indent}{key}{colon}");
        } else {
            let _ = write!(result, "{line_break}{new_indent}{key}{colon}");
        }
        result.push_str(&stringify_snippet_value(
            schema,
            value,
            &object_indent,
            depth.saturating_add(1),
            indentation,
            new_line_first,
            indent_first_object,
            should_indent_with_tab,
            false,
            0,
        ));
        is_first = false;
    }
    let _ = consecutive_arrays;
    result
}

fn object_entries(schema: &Schema, object: SchemaRef) -> Vec<(String, &Val)> {
    schema
        .node(object)
        .keys()
        .into_iter()
        .filter_map(|key| {
            schema
                .node(object)
                .get(&key)
                .map(|value| (key.to_string(), value))
        })
        .collect()
}

fn snippet_literal(value: &Val) -> String {
    match value {
        Val::Str(value) if value.starts_with('^') => value[1..].to_owned(),
        Val::Str(value) if matches!(value.as_ref(), "true" | "false") => {
            format!("\"{value}\"")
        }
        _ => val_as_scalar_text(value).unwrap_or_default(),
    }
}

fn schema_type(schema: &Schema, schema_ref: SchemaRef) -> Option<String> {
    let node = schema.node(schema_ref);
    if let Some(Val::Str(kind)) = node.get("type") {
        return Some(kind.to_string());
    }
    if let Some(Val::Arr(types)) = node.get("type") {
        return schema
            .items(*types)
            .first()
            .and_then(Val::as_str)
            .map(str::to_owned);
    }
    if node.get("properties").is_some() {
        return Some("object".to_owned());
    }
    if node.get("items").is_some() {
        return Some("array".to_owned());
    }
    if node.get("anyOf").is_some() {
        return Some("anyOf".to_owned());
    }
    None
}

fn string_array(schema: &Schema, value: Option<&Val>) -> Vec<String> {
    let Some(Val::Arr(items)) = value else {
        return Vec::new();
    };
    schema
        .items(*items)
        .iter()
        .filter_map(Val::as_str)
        .map(str::to_owned)
        .collect()
}

fn val_as_scalar_text(value: &Val) -> Option<String> {
    match value {
        Val::Null => Some("null".to_owned()),
        Val::Bool(value) => Some(value.to_string()),
        Val::Num(value) => Some(number_as_text(value)),
        Val::Str(value) => Some(value.to_string()),
        Val::Obj(_) | Val::Arr(_) => None,
    }
}

fn number_as_text(value: &serde_json::Number) -> String {
    value
        .as_f64()
        .map_or_else(|| value.to_string(), number_to_string)
}

fn value_as_text(schema: &Schema, value: &Val, single_quote: bool) -> String {
    to_yaml_string_scalar(&js_value_as_string(schema, value), single_quote)
}

fn js_value_as_string(schema: &Schema, value: &Val) -> String {
    match value {
        Val::Null => "null".to_owned(),
        Val::Bool(value) => value.to_string(),
        Val::Num(value) => number_as_text(value),
        Val::Str(value) => value.to_string(),
        Val::Obj(_) => "[object Object]".to_owned(),
        Val::Arr(items) => schema
            .items(*items)
            .iter()
            .map(|value| {
                if matches!(value, Val::Null) {
                    String::new()
                } else {
                    js_value_as_string(schema, value)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
    }
}

pub(super) fn plain_snippet_value(value: String) -> String {
    let mut value = value;
    if let Some(start) = value.find("${1:") {
        let body_start = start + "${1:".len();
        if let Some(end) = value[body_start..].rfind('}') {
            let replacement = value[body_start..body_start + end].to_owned();
            value.replace_range(start..=body_start + end, &replacement);
        }
    }
    value
}

pub(super) fn plain_text_from_snippet(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let body = &after[..end];
        if let Some((_, default)) = body.split_once(':') {
            out.push_str(default);
        } else if let Some((_, choices)) = body.split_once('|') {
            out.push_str(choices.split(',').next().unwrap_or_default());
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    let value = strip_tabstops(&out);
    let mut unescaped = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\'
            && chars
                .peek()
                .is_some_and(|next| *next == '$' || *next == '}' || *next == '\\')
        {
            unescaped.push(chars.next().unwrap_or_default());
        } else {
            unescaped.push(ch);
        }
    }
    unescaped
}

fn strip_tabstops(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            out.push(ch);
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else if ch == '$' {
            let mut digits = 0;
            while chars.peek().is_some_and(char::is_ascii_digit) {
                chars.next();
                digits += 1;
            }
            if digits == 0 {
                out.push('$');
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub(super) fn snippet_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if matches!(chars.peek(), Some('$' | '}' | '\\')) {
                out.push_str("\\\\");
            } else {
                out.push(ch);
            }
            continue;
        }
        if matches!(ch, '$' | '}') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

pub(super) fn reindex_snippets(text: &str, offset: usize) -> (String, usize) {
    let mut result = String::with_capacity(text.len());
    let mut max_index = 0;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '$' {
            result.push(ch);
            continue;
        }
        if chars.peek() == Some(&'{') {
            let mut index = String::new();
            let mut probe = chars.clone();
            probe.next();
            while probe.peek().is_some_and(char::is_ascii_digit) {
                index.push(probe.next().unwrap_or_default());
            }
            let separator = probe.peek().copied();
            if !index.is_empty() && matches!(separator, Some(':' | '|')) {
                let number = index.parse::<usize>().unwrap_or(0);
                if separator == Some(':') {
                    max_index = max_index.max(number);
                }
                result.push_str("${");
                result.push_str(&number.saturating_add(offset).to_string());
                result.push(separator.unwrap_or_default());
                chars.next();
                for _ in index.chars() {
                    chars.next();
                }
                chars.next();
            } else {
                result.push('$');
                result.push(chars.next().unwrap_or_default());
            }
            continue;
        }
        let mut digits = String::new();
        while chars.peek().is_some_and(char::is_ascii_digit) {
            digits.push(chars.next().unwrap_or_default());
        }
        if digits.is_empty() {
            result.push('$');
        } else {
            let number = digits.parse::<usize>().unwrap_or(0);
            max_index = max_index.max(number);
            result.push('$');
            result.push_str(&number.saturating_add(offset).to_string());
        }
    }
    (result, max_index)
}
