//! Insert text builders from yls `yamlCompletion.ts`.

use std::borrow::{Borrow, Cow};
use std::collections::HashSet;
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
) -> Option<String> {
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
                let mut insert_text = SnippetStringifier {
                    schema,
                    indentation: options.indentation,
                    settings: SnippetSettings {
                        new_line_first: true,
                        indent_first_object: false,
                        should_indent_with_tab: false,
                    },
                    existing: &HashSet::new(),
                }
                .value(body, 1)?;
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
            return Some(format!(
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
            ));
        }
        if let Some(items) = property_node.get("items") {
            if matches!(schema_type.as_deref(), Some("array"))
                && let Some(Val::Arr(default)) = property_node.get("default")
            {
                if schema.items(*default).is_empty() {
                    return Some(format!("{result_text} []{separator_after}"));
                }
                let mut insert_index = 1;
                let insert_text = get_insert_template_for_value(
                    schema,
                    &Val::Arr(*default),
                    indent,
                    &mut insert_index,
                    options,
                    separator_after,
                    0,
                );
                return Some(format!("{result_text}{}", insert_text.trim_end()));
            }
            let item_text =
                get_insert_text_for_array(schema, items, separator_after, 1, indent, options, 0);
            return Some(format!("{result_text}\n{indent}- {}", item_text.text));
        }
        if proposal_count == 0 {
            value = Some(match schema_type.as_deref() {
                Some("boolean" | "string" | "anyOf") => " $1".to_owned(),
                Some("object") => format!("\n{indent}"),
                Some("array") => format!("\n{indent}- "),
                Some("number" | "integer") => " ${1:0}".to_owned(),
                Some("null") => " ${1:null}".to_owned(),
                _ => return Some(property_text),
            });
        }
    }
    if value.is_none() || (proposal_count > 1 && !has_required_default) {
        value = Some(" $1".to_owned());
    }
    Some(format!(
        "{result_text}{}{separator_after}",
        value.unwrap_or_default()
    ))
}

#[allow(
    clippy::too_many_lines,
    reason = "keeps the oracle's skeleton rules in order"
)]
pub(super) fn get_insert_text_for_object(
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

/// `YamlCompletion.getInsertTextForGuessedValue`.
fn get_insert_text_for_guessed_value(
    schema: &Schema,
    value: &Val,
    type_name: Option<&str>,
    options: InsertOptions<'_>,
) -> String {
    match value {
        Val::Null => "${1:null}".to_owned(),
        Val::Str(value) if matches!(type_name, Some("number" | "integer")) => {
            format!("${{1:{value}}}")
        }
        Val::Str(value) => {
            let value = to_yaml_string_scalar(value, false);
            format!("${{1:{}}}", snippet_escape(&value))
        }
        Val::Bool(value) => format!("${{1:{value}}}"),
        Val::Num(value) => format!("${{1:{}}}", number_as_text(value)),
        Val::Obj(_) | Val::Arr(_) => get_insert_text_for_value(schema, value, type_name, options),
    }
}

/// `YamlCompletion.getInsertTextForValue`.
pub(super) fn get_insert_text_for_value(
    schema: &Schema,
    value: &Val,
    type_name: Option<&str>,
    options: InsertOptions<'_>,
) -> String {
    match value {
        Val::Obj(_) | Val::Arr(_) => get_insert_template_for_value(
            schema,
            value,
            options.indentation,
            &mut 1,
            options,
            "",
            0,
        ),
        Val::Str(value) if type_name == Some("string") => {
            snippet_escape(&to_yaml_string_scalar(value, options.single_quote))
        }
        _ => snippet_escape(&val_as_scalar_text(value).unwrap_or_default()),
    }
}

fn get_insert_template_for_value(
    schema: &Schema,
    value: &Val,
    indent: &str,
    index: &mut usize,
    options: InsertOptions<'_>,
    separator_after: &str,
    depth: usize,
) -> String {
    if depth >= oxyaml_syntax::MAX_DEPTH {
        return String::new();
    }
    match value {
        Val::Arr(values) => {
            let mut text = String::from("\n");
            for value in schema.items(*values) {
                let slot = *index;
                *index = index.saturating_add(1);
                let value = js_value_as_string(schema, value);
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
                        depth + 1,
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

#[derive(Clone, Copy)]
pub(super) struct SnippetSettings {
    pub(super) new_line_first: bool,
    pub(super) indent_first_object: bool,
    pub(super) should_indent_with_tab: bool,
}

impl SnippetSettings {
    pub(super) const VALUE: Self = Self {
        new_line_first: true,
        indent_first_object: true,
        should_indent_with_tab: true,
    };
}

/// `stringifyObject` (yls `utils/json.ts`), preserving the first object's indentation within an array.
pub(super) struct SnippetStringifier<'a> {
    pub(super) schema: &'a Schema,
    pub(super) indentation: &'a str,
    pub(super) settings: SnippetSettings,
    pub(super) existing: &'a HashSet<String>,
}

impl SnippetStringifier<'_> {
    fn new_indent(&self, indent: &str, depth: usize) -> String {
        if depth > 0 || self.settings.should_indent_with_tab {
            format!("{indent}{}", self.indentation)
        } else {
            String::new()
        }
    }

    /// `YamlCompletion.getInsertTextForSnippetValue`.
    pub(super) fn value(&self, value: &Val, depth: usize) -> Option<String> {
        self.stringify(value, "", depth, 0, 0)
    }

    pub(super) fn entries(&self, entries: Vec<(String, impl Borrow<Val>)>) -> Option<String> {
        self.entries_at(entries, "", 0, 0)
    }

    fn stringify(
        &self,
        value: &Val,
        indent: &str,
        depth: usize,
        arrays: usize,
        nesting: usize,
    ) -> Option<String> {
        if nesting >= oxyaml_syntax::MAX_DEPTH {
            return None;
        }
        let result = match value {
            Val::Arr(items) => {
                let mut depth = depth;
                let new_indent = self.new_indent(indent, depth);
                let mut result = String::new();
                for value in self.schema.items(*items) {
                    match value {
                        Val::Obj(object) => {
                            depth += 1;
                            let entries = object_entries(self.schema, *object)
                                .into_iter()
                                .enumerate()
                                .map(|(index, (key, value))| {
                                    let prefix = if index == 0 { "- " } else { "  " };
                                    (format!("{}{key}", prefix.repeat(arrays + 1)), value)
                                })
                                .collect();
                            result.push_str(&self.entries_at(
                                entries,
                                indent,
                                depth,
                                nesting + 1,
                            )?);
                        }
                        Val::Arr(_) => {
                            depth += 1;
                            result.push_str(&self.stringify(
                                value,
                                indent,
                                depth,
                                arrays + 1,
                                nesting + 1,
                            )?);
                        }
                        // Object.keys(null) fails in the oracle's prependToObject.
                        Val::Null => return None,
                        _ => {
                            let _ = write!(result, "\n{new_indent}- {}", snippet_literal(value));
                        }
                    }
                }
                result
            }
            Val::Obj(object) => {
                self.entries_at(object_entries(self.schema, *object), indent, depth, nesting)?
            }
            _ => snippet_literal(value),
        };
        Some(result)
    }

    fn entries_at(
        &self,
        entries: Vec<(String, impl Borrow<Val>)>,
        indent: &str,
        depth: usize,
        nesting: usize,
    ) -> Option<String> {
        if entries.is_empty() {
            return Some(String::new());
        }
        let new_indent = self.new_indent(indent, depth);
        let mut result = if depth > 0 || self.settings.new_line_first {
            String::from("\n")
        } else {
            String::new()
        };
        let mut is_first = true;
        for (key, value) in entries {
            if depth == 0 && self.existing.contains(&key) {
                continue;
            }
            let value = value.borrow();
            let is_object = matches!(value, Val::Obj(_) | Val::Arr(_) | Val::Null);
            let colon = if is_object { ":" } else { ": " };
            let array_compensation = if is_object
                && (key.starts_with(oxyaml_syntax::is_js_space) || key.contains('-'))
            {
                self.indentation
            } else {
                ""
            };
            let object_indent = format!("{new_indent}{array_compensation}");
            let line_break = if is_first { "" } else { "\n" };
            let line_indent = if depth == 0 && is_first && !self.settings.indent_first_object {
                indent
            } else {
                &new_indent
            };
            let _ = write!(result, "{line_break}{line_indent}{key}{colon}");
            result.push_str(&self.stringify(value, &object_indent, depth + 1, 0, nesting + 1)?);
            is_first = false;
        }
        Some(result)
    }
}

pub(super) fn array_snippet_entries<'a>(
    schema: &'a Schema,
    value: &'a Val,
) -> Vec<(String, Cow<'a, Val>)> {
    let entries: Vec<_> = match value {
        Val::Obj(object) => object_entries(schema, *object)
            .into_iter()
            .map(|(key, value)| (key, Cow::Borrowed(value)))
            .collect(),
        Val::Arr(items) => schema
            .items(*items)
            .iter()
            .enumerate()
            .map(|(index, value)| (index.to_string(), Cow::Borrowed(value)))
            .collect(),
        Val::Str(value) => value
            .chars()
            .enumerate()
            .map(|(index, value)| {
                (
                    index.to_string(),
                    Cow::Owned(Val::Str(value.to_string().into())),
                )
            })
            .collect(),
        _ => Vec::new(),
    };
    entries
        .into_iter()
        .enumerate()
        .map(|(index, (key, value))| {
            let prefix = if index == 0 && !key.starts_with('-') {
                "- "
            } else {
                "  "
            };
            (format!("{prefix}{key}"), value)
        })
        .collect()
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

pub(super) fn js_value_as_string(schema: &Schema, value: &Val) -> String {
    fn append(schema: &Schema, value: &Val, depth: usize, output: &mut String) {
        if depth >= oxyaml_syntax::MAX_DEPTH {
            return;
        }
        match value {
            Val::Obj(_) => output.push_str("[object Object]"),
            Val::Arr(items) => {
                for (index, item) in schema.items(*items).iter().enumerate() {
                    if index > 0 {
                        output.push(',');
                    }
                    if !matches!(item, Val::Null) {
                        append(schema, item, depth + 1, output);
                    }
                }
            }
            _ => output.push_str(&val_as_scalar_text(value).unwrap_or_default()),
        }
    }

    let mut output = String::new();
    append(schema, value, 0, &mut output);
    output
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
