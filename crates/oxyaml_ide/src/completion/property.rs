//! `getPropertyCompletions` and its parent-skeleton collector from yls `yamlCompletion.js`.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use indexmap::IndexSet;

use oxyaml_schema::{Schema, SchemaMatch, SchemaNode, SchemaRef, Val};
use oxyaml_syntax::{Ast, NodeKind, Source, js_trim};
use serde_json::{Value, json};

use super::CompletionOptions;
use super::context::{CompletionContext, CompletionObject, same_source};
use super::insert_text::{
    InsertOptions, SnippetSettings, get_insert_text_for_property, plain_text_from_snippet,
    reindex_snippets,
};

use super::value::{ValueTypes, is_composite};

struct ParentGroup {
    schema: SchemaRef,
    title: String,
    sort_text: String,
    description: Option<String>,
    indent: String,
    insert_texts: Vec<String>,
}

/// `YAMLCompletion.addPropertyCompletions` (yamlCompletion.js).
pub(super) fn get_property_completions(
    schema: &Schema,
    ast: &Ast,
    sources: &[Source<'_>],
    object: &CompletionObject<'_>,
    matching_schemas: &[SchemaMatch],
    collector: &mut Collector<'_>,
    ignore_scalars: bool,
) {
    let source = |node| sources[ast.node(node).source.index()];
    let is_original = |candidate| {
        object
            .original
            .is_some_and(|node| same_source(candidate, Source::Node(node)))
    };
    let match_original = matching_schemas.iter().any(|matching| {
        is_original(source(matching.node))
            && matching
                .schema
                .is_some_and(|schema_ref| schema.node(schema_ref).get("properties").is_some())
    });
    collector.existing.extend(existing_keys(object));
    collector.one_of_schema_matches = one_of_schema_matches(schema, matching_schemas);
    collector.indent_compensation = object.indent_compensation(collector.context);
    let has_colon = collector.context.overwrite_line().contains(':');
    for matching in matching_schemas {
        if collector.halted {
            break;
        }
        let node_source = source(matching.node);
        let matches_completion_node = (!match_original
            && object
                .node
                .is_some_and(|node| same_source(node_source, Source::Node(node))))
            || (!has_colon
                && (is_original(node_source)
                    || ast
                        .node(matching.node)
                        .parent
                        .is_some_and(|parent| is_original(source(parent)))));
        let Some(schema_ref) = matching.schema else {
            continue;
        };
        if matches_completion_node && !matching.inverted {
            collector.add_schema(
                schema,
                schema_ref,
                matching.closest_title.as_deref(),
                object,
                ignore_scalars,
            );
        }
        if object
            .parent
            .is_some_and(|parent| same_source(node_source, parent))
        {
            let first_array_item = object.properties.len() == 1;
            collector.collect_default_snippets(
                schema,
                schema_ref,
                SnippetSettings {
                    new_line_first: false,
                    indent_first_object: !first_array_item,
                    should_indent_with_tab: first_array_item,
                },
                1,
            );
        }
    }
}

pub(super) struct Collector<'a> {
    pub(super) context: &'a CompletionContext<'a>,
    pub(super) options: CompletionOptions<'a>,
    items: Vec<Value>,
    proposed: HashMap<String, usize>,
    parents: Vec<ParentGroup>,
    pub(super) existing: HashSet<String>,
    pub(super) halted: bool,
    one_of_schema_matches: bool,
    indent_compensation: String,
}

impl<'a> Collector<'a> {
    pub(super) fn new(context: &'a CompletionContext<'a>, options: CompletionOptions<'a>) -> Self {
        Self {
            context,
            options,
            items: Vec::new(),
            proposed: HashMap::new(),
            parents: Vec::new(),
            existing: HashSet::new(),
            halted: false,
            one_of_schema_matches: false,
            indent_compensation: String::new(),
        }
    }

    pub(super) fn insert_options(&self) -> InsertOptions<'a> {
        InsertOptions {
            indentation: self.options.indentation,
            single_quote: self.options.single_quote,
            disable_default_properties: self.options.disable_default_properties,
        }
    }

    fn add_schema(
        &mut self,
        schema: &Schema,
        schema_ref: SchemaRef,
        closest_title: Option<&str>,
        object: &CompletionObject<'_>,
        ignore_scalars: bool,
    ) {
        self.collect_default_snippets(
            schema,
            schema_ref,
            SnippetSettings {
                new_line_first: false,
                indent_first_object: false,
                should_indent_with_tab: self.context.overwrite_line().trim_start().starts_with('-'),
            },
            0,
        );
        let node = schema.node(schema_ref);
        let max_properties = node.get("maxProperties").and_then(number_as_usize);
        let has_room = max_properties.is_none_or(|max| {
            object.properties.len() < max
                || (object.properties.len() == max
                    && !js_trim(self.context.overwrite_line()).is_empty())
        });

        if has_room && let Some(Val::Obj(properties)) = node.get("properties") {
            let properties = schema.node(*properties);
            let required = string_array(schema, node.get("required"));
            let insert_options = self.insert_options();
            let indent = format!("{}{}", self.indent_compensation, self.options.indentation);
            for key in properties.keys() {
                let Some(Val::Obj(property_ref)) = properties.get(&key) else {
                    continue;
                };
                let property_node = schema.node(*property_ref);
                if truthy(property_node.get("deprecationMessage"))
                    || truthy(property_node.get("doNotSuggest"))
                {
                    continue;
                }
                self.add_array_property_proposal(
                    schema,
                    &property_node,
                    object,
                    &key,
                    ignore_scalars,
                );
                if self.existing.contains(key.as_ref()) {
                    continue;
                }
                let is_required = required.iter().any(|required| required == key.as_ref());
                let Some(insert_text) = get_insert_text_for_property(
                    schema,
                    &key,
                    Some(*property_ref),
                    "",
                    &indent,
                    is_required,
                    insert_options,
                ) else {
                    self.halted = true;
                    return;
                };
                let documentation = completion_documentation(
                    property_node.get_str("markdownDescription"),
                    property_node.get_str("description"),
                    self.options.markdown_support,
                );
                if !(self.options.parent_skeleton_selected_first
                    && object.original_is_empty
                    && !required.is_empty())
                {
                    self.add_key_completion(&key, &insert_text, &documentation);
                }
                if self.halted {
                    return;
                }
                if is_required {
                    self.add_to_parent(schema, schema_ref, closest_title, &key, insert_text);
                }
            }
        }

        if matches!(object.parent, Some(Source::Node(parent)) if matches!(parent.kind, NodeKind::Seq(_)))
            && node.get_str("type") != Some("object")
            && !is_composite(&node)
        {
            self.add_schema_value_completions(
                schema,
                schema_ref,
                &mut ValueTypes::default(),
                ignore_scalars,
                false,
            );
        }

        if node.get_str("type") == Some("object")
            && !matches!(node.get("additionalProperties"), Some(Val::Bool(false)))
        {
            self.add_property_names(schema, node.get("propertyNames"));
        }
    }

    fn add_key_completion(&mut self, key: &str, insert_text: &str, documentation: &Value) {
        let text = if key.starts_with(self.context.existing_key_text)
            && self.context.overwrite_line().contains(':')
        {
            key
        } else {
            insert_text
        };
        self.add(
            json!({
                "kind": 10, "label": key, "insertText": text,
                "insertTextFormat": 2, "documentation": documentation
            }),
            self.one_of_schema_matches,
        );
    }

    fn add_array_property_proposal(
        &mut self,
        schema: &Schema,
        property: &SchemaNode<'_>,
        object: &CompletionObject<'_>,
        key: &str,
        ignore_scalars: bool,
    ) {
        if property.get_str("type") != Some("array")
            || !self.context.has_empty_array_property(object, key)
        {
            return;
        }
        match property.get("items") {
            Some(Val::Arr(items)) => {
                if let Some(Val::Obj(item)) = schema.items(*items).first() {
                    self.add_schema_value_completions(
                        schema,
                        *item,
                        &mut ValueTypes::default(),
                        ignore_scalars,
                        true,
                    );
                }
            }
            Some(Val::Obj(item)) if schema.node(*item).get_str("type") == Some("object") => {
                self.add_array_item_value_completion(schema, *item);
            }
            _ => {}
        }
    }

    pub(super) fn add(&mut self, mut item: Value, one_of_schema_matches: bool) {
        if self.halted {
            return;
        }
        let Some(label) = item["label"].as_str().filter(|label| !label.is_empty()) else {
            return;
        };
        let label = label.replace('\n', "↵").replace("\\n", "↵");
        let label = if label.encode_utf16().count() > 60 {
            let short_label = format!(
                "{}...",
                js_trim(&String::from_utf16_lossy(
                    &label.encode_utf16().take(57).collect::<Vec<_>>()
                ))
            );
            if !self.proposed.contains_key(&short_label) && !self.existing.contains(&short_label) {
                short_label
            } else {
                label
            }
        } else {
            label
        };
        let regex = label.eq_ignore_ascii_case("regular expression");
        let (label, text) = if regex {
            // YLS exits the entire request's proposal loop if the documentation lookup or JSON.parse throws.
            let Some(expression) = self.regular_expression(&item) else {
                self.halted = true;
                return;
            };
            (expression.clone(), expression)
        } else {
            let Some(text) = item["insertText"].as_str() else {
                return;
            };
            let text = self
                .quote_single_character(text)
                .unwrap_or_else(|| text.strip_suffix("$1").unwrap_or(text).to_owned());
            (label, text)
        };
        if self.existing.contains(&label) {
            return;
        }
        let text = format!("{}{text}", self.context.array_prefix_indentation);
        item["label"] = json!(label);
        item["insertText"] = json!(text);
        set_text_edit(&mut item, &text, self.context, regex);
        collect_completion_item(
            &mut self.items,
            &mut self.proposed,
            item,
            one_of_schema_matches,
        );
    }

    fn quote(&self) -> char {
        if self.options.single_quote { '\'' } else { '"' }
    }

    fn regular_expression(&self, item: &Value) -> Option<String> {
        let docs = item["documentation"]["value"].as_str()?;
        let encoded = docs.split(':').nth(1)?;
        let expression = serde_json::from_str::<Value>(encoded).ok()?;
        let quote = self.quote();
        Some(format!(
            "{quote}\\{}{quote}",
            json_value_as_string(&expression)
        ))
    }

    fn quote_single_character(&self, text: &str) -> Option<String> {
        if !text.contains(':') {
            return None;
        }
        let rendered = snippet_markdown(text);
        let (key, value) = rendered.split_once(':')?;
        let value = value.trim_start_matches(oxyaml_syntax::is_js_space);
        if key.is_empty() || key.contains('"') || !matches!(value, "'" | "\"" | "\\") {
            return None;
        }
        let quote = self.quote();
        Some(format!("{key}: {quote}\\{value}{quote}"))
    }

    fn add_to_parent(
        &mut self,
        schema: &Schema,
        schema_ref: SchemaRef,
        closest_title: Option<&str>,
        key: &str,
        insert_text: String,
    ) {
        if let Some(parent) = self
            .parents
            .iter_mut()
            .find(|parent| parent.schema == schema_ref)
        {
            if !parent.insert_texts.contains(&insert_text) {
                parent.insert_texts.push(insert_text);
            }
            return;
        }
        let node = schema.node(schema_ref);
        let type_name = schema_type_name(schema, schema_ref, closest_title);
        self.parents.push(ParentGroup {
            schema: schema_ref,
            sort_text: format!("_{}", type_name.as_deref().unwrap_or("undefined")),
            title: type_name.unwrap_or_else(|| key.to_owned()),
            description: node
                .get_str("markdownDescription")
                .filter(|text| !text.is_empty())
                .or_else(|| node.get_str("description"))
                .filter(|text| !text.is_empty())
                .map(str::to_owned),
            indent: self.indent_compensation.clone(),
            insert_texts: vec![insert_text],
        });
    }

    /// `YAMLCompletion.finalizeParentCompletion` (yamlCompletion.js).
    pub(super) fn finish(mut self) -> Vec<Value> {
        for parent in self.parents {
            let mut offset = 0;
            let mut pieces = Vec::with_capacity(parent.insert_texts.len());
            for text in parent.insert_texts {
                let (reindexed, max_index) = reindex_snippets(&text, offset);
                offset = offset.saturating_add(max_index);
                pieces.push(reindexed);
            }
            let mut insert_text = pieces.join(&format!("\n{}", parent.indent));
            if let Some(trimmed) = insert_text.strip_suffix("$1") {
                insert_text.truncate(trimmed.len());
            }
            let markdown = snippet_markdown(&insert_text);
            insert_text.insert_str(0, self.context.array_prefix_indentation);
            let mut documentation = parent
                .description
                .map_or_else(String::new, |value| format!("{value}\n\n----\n\n"));
            let _ = write!(documentation, "```yaml\n{}{markdown}\n```", parent.indent);
            let mut item = item_json(
                &parent.title,
                &insert_text,
                7,
                json!({"kind": "markdown", "value": documentation}),
                self.context,
                true,
            );
            item["sortText"] = json!(parent.sort_text);
            self.items.push(item);
        }

        if !self.options.snippet_support {
            for item in &mut self.items {
                if item["insertTextFormat"] == 2 {
                    let text =
                        plain_text_from_snippet(item["insertText"].as_str().unwrap_or_default());
                    item["insertTextFormat"] = json!(1);
                    replace_insert_text(item, &text);
                }
            }
        }
        deduplicate(self.items)
    }

    fn add_property_names(&mut self, schema: &Schema, property_names: Option<&Val>) {
        let mut description = String::new();
        let mut label = "property";
        let mut candidates = None;
        match property_names {
            Some(Val::Obj(reference)) => {
                let names = schema.node(*reference);
                if truthy(names.get("deprecationMessage")) || truthy(names.get("doNotSuggest")) {
                    return;
                }
                description.push_str(
                    names
                        .get_str("markdownDescription")
                        .filter(|s| !s.is_empty())
                        .or_else(|| names.get_str("description"))
                        .unwrap_or_default(),
                );
                if let Some(pattern) = names.get_str("pattern").filter(|s| !s.is_empty()) {
                    let _ = write!(description, "\n\n**Pattern:** `{pattern}`");
                }
                label = names
                    .get_str("title")
                    .filter(|s| !s.is_empty())
                    .unwrap_or("property");
                let mut impossible = false;
                candidates = property_name_candidates(
                    schema,
                    *reference,
                    &mut HashSet::new(),
                    &mut impossible,
                );
                if impossible {
                    return;
                }
            }
            Some(Val::Bool(true)) => {}
            _ => return,
        }
        let documentation = if self.options.markdown_support && !description.is_empty() {
            json!({"kind": "markdown", "value": description})
        } else {
            Value::Null
        };
        if let Some(candidates) = candidates {
            for key in candidates {
                let mut item = json!({
                    "kind": 10, "label": key, "insertText": format!("{key}: "),
                    "insertTextFormat": 1
                });
                if !documentation.is_null() {
                    item["documentation"] = documentation.clone();
                }
                self.add(item, self.one_of_schema_matches);
            }
        } else {
            let mut item = json!({
                "kind": 10, "label": label, "insertText": format!("${{1:{label}}}: "),
                "insertTextFormat": 2
            });
            if !documentation.is_null() {
                item["documentation"] = documentation;
            }
            self.add(item, self.one_of_schema_matches);
        }
    }
}

/// Placeholder rendering in `YAMLCompletion.finalizeParentCompletion` (yamlCompletion.js).
pub(super) fn snippet_markdown(text: &str) -> String {
    let mut rendered = String::new();
    for line in text.split_inclusive(['\n', '\r', '\u{2028}', '\u{2029}']) {
        let placeholder = line.match_indices("${").find_map(|(start, _)| {
            let after = &line[start + 2..];
            let body = after.trim_start_matches(|ch: char| ch.is_ascii_digit());
            if body.len() == after.len() {
                return None;
            }
            let body = body.strip_prefix([':', '|'])?;
            let end = body.rfind('}')?;
            Some((start, &body[..end], &body[end + 1..]))
        });
        if let Some((start, body, rest)) = placeholder {
            rendered.push_str(&line[..start]);
            rendered.push_str(body);
            rendered.push_str(rest);
        } else {
            rendered.push_str(line);
        }
    }

    let mut text = rendered.as_str();
    let mut plain = String::with_capacity(text.len());
    while let Some((prefix, rest)) = text.split_once('$') {
        plain.push_str(prefix);
        text = rest.trim_start_matches(|ch: char| ch.is_ascii_digit());
        if rest.len() == text.len() {
            plain.push('$');
        }
    }
    plain.push_str(text);
    plain
}

/// `YAMLCompletion.getPropertyNamesCandidates` (yamlCompletion.js).
fn property_name_candidates<'a>(
    schema: &'a Schema,
    reference: SchemaRef,
    active: &mut HashSet<SchemaRef>,
    impossible: &mut bool,
) -> Option<IndexSet<&'a str>> {
    if active.len() >= oxyaml_syntax::MAX_DEPTH || !active.insert(reference) {
        return None;
    }
    let node = schema.node(reference);
    let branches = |key| match node.get(key) {
        Some(Val::Arr(branches)) => schema.items(*branches),
        _ => &[],
    };
    let mut intersection: Option<IndexSet<&str>> = None;
    for branch in branches("allOf") {
        if let Val::Obj(branch) = branch
            && let Some(values) = property_name_candidates(schema, *branch, active, impossible)
        {
            let values = if let Some(current) = intersection {
                current.into_iter().filter(|v| values.contains(v)).collect()
            } else {
                values
            };
            if values.is_empty() {
                *impossible = true;
                active.remove(&reference);
                return Some(values);
            }
            intersection = Some(values);
        }
    }
    let values = intersection.or_else(|| {
        let mut values: IndexSet<_> = node.get_str("const").into_iter().collect();
        values.extend(branches("enum").iter().filter_map(Val::as_str));
        for branch in branches("anyOf").iter().chain(branches("oneOf")) {
            if let Val::Obj(branch) = branch
                && let Some(branch_values) =
                    property_name_candidates(schema, *branch, active, impossible)
            {
                values.extend(branch_values);
            }
        }
        (!values.is_empty()).then_some(values)
    });
    active.remove(&reference);
    values
}

fn existing_keys(object: &CompletionObject<'_>) -> HashSet<String> {
    object
        .properties
        .iter()
        .filter_map(|&pair| {
            if object
                .current_property
                .is_some_and(|current| std::ptr::eq(pair, current))
            {
                return None;
            }
            Some(pair.key.as_scalar()?.value.js_value().to_js_string())
        })
        .collect()
}

fn one_of_schema_matches(schema: &Schema, matching_schemas: &[SchemaMatch]) -> bool {
    let Some(one_of) = matching_schemas.iter().find_map(|matching| {
        let schema_ref = matching.schema?;
        match schema.node(schema_ref).get("oneOf") {
            Some(Val::Arr(one_of)) => Some(*one_of),
            _ => None,
        }
    }) else {
        return false;
    };
    let branches = schema.items(one_of);
    if branches.len() >= matching_schemas.len() {
        return false;
    }
    branches.iter().enumerate().any(|(index, branch)| {
        let Some(matching) = matching_schemas.get(index) else {
            return false;
        };
        let Some(matching_ref) = matching.schema else {
            return false;
        };
        if schema.node(matching_ref).get("oneOf").is_some() {
            return false;
        }
        let Val::Obj(branch_ref) = branch else {
            return false;
        };
        schema.node(*branch_ref).get("properties") == schema.node(matching_ref).get("properties")
    })
}

fn collect_completion_item(
    items: &mut Vec<Value>,
    proposed: &mut HashMap<String, usize>,
    mut item: Value,
    one_of_schema_matches: bool,
) {
    let Some(label) = item.get("label").and_then(Value::as_str).map(str::to_owned) else {
        return;
    };
    let Some(&existing_index) = proposed.get(&label) else {
        proposed.insert(label, items.len());
        items.push(item);
        return;
    };
    let existing_text = items[existing_index]["insertText"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let adding_text = item["insertText"].as_str().unwrap_or_default();
    if existing_text != adding_text {
        if let Some(merged) =
            merge_simple_insert_texts(&label, &existing_text, adding_text, one_of_schema_matches)
        {
            replace_insert_text(&mut items[existing_index], &merged);
        } else {
            proposed.insert(label, items.len());
            items.push(item.clone());
        }
    }
    let existing = &mut items[existing_index];
    if (existing["documentation"].is_null() || existing["documentation"] == "")
        && !item["documentation"].is_null()
        && item["documentation"] != ""
    {
        existing["documentation"] = item["documentation"].take();
    }
    if existing["detail"].is_null() && !item["detail"].is_null() {
        existing["detail"] = item["detail"].take();
    }
}

fn replace_insert_text(item: &mut Value, text: &str) {
    item["insertText"] = json!(text);
    if let Some(edit) = item.get_mut("textEdit") {
        edit["newText"] = json!(text);
    }
}

fn merge_simple_insert_texts(
    label: &str,
    existing: &str,
    adding: &str,
    one_of_schema_matches: bool,
) -> Option<String> {
    if existing.contains('\n') || adding.contains('\n') {
        let is_null_object = |text: &str| {
            text.find('\n')
                .is_some_and(|newline| newline > 0 && text[newline..].trim().is_empty())
        };
        if one_of_schema_matches
            && is_null_object(existing)
            && !is_null_object(adding)
            && !adding.starts_with('\n')
        {
            return Some(adding.to_owned());
        }
        return None;
    }
    let mut values = get_values_from_insert_text(existing);
    values.extend(get_values_from_insert_text(adding));
    match values.as_slice() {
        [] => None,
        [value] => Some(format!("{label}: ${{1:{value}}}")),
        _ => Some(format!("{label}: ${{1|{}|}}", values.join(","))),
    }
}

fn get_values_from_insert_text(insert_text: &str) -> Vec<String> {
    let value = insert_text
        .split_once(':')
        .map_or(insert_text, |(_, value)| value)
        .trim();
    if value.is_empty() {
        return Vec::new();
    }
    if let Some(value) = value
        .strip_prefix("${1:")
        .and_then(|value| value.strip_suffix('}'))
    {
        return value.split(',').map(str::to_owned).collect();
    }
    if let Some(value) = value
        .strip_prefix("${1|")
        .and_then(|value| value.strip_suffix("|}"))
    {
        return value.split(',').map(str::to_owned).collect();
    }
    vec![value.to_owned()]
}

fn item_json(
    label: &str,
    text: &str,
    kind: u8,
    documentation: Value,
    context: &CompletionContext,
    snippet_support: bool,
) -> Value {
    let mut item = json!({
        "label": label,
        "kind": kind,
        "insertText": text,
        "insertTextFormat": if snippet_support { 2 } else { 1 }
    });
    set_text_edit(&mut item, text, context, false);
    if !documentation.is_null() {
        item["documentation"] = documentation;
    }
    item
}

fn set_text_edit(item: &mut Value, text: &str, context: &CompletionContext<'_>, force: bool) {
    if force || context.overwrite_range.start.line == context.overwrite_range.end.line {
        item["textEdit"] = json!({
            "newText": text,
            "range": {
                "start": {"line": context.overwrite_range.start.line, "character": context.overwrite_range.start.col},
                "end": {"line": context.overwrite_range.end.line, "character": context.overwrite_range.end.col}
            }
        });
    }
}

fn json_value_as_string(value: &Value) -> String {
    match value {
        Value::String(value) => value.clone(),
        Value::Object(_) => "[object Object]".to_owned(),
        Value::Array(values) => values
            .iter()
            .map(|value| {
                if value.is_null() {
                    String::new()
                } else {
                    json_value_as_string(value)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Number(value) => value
            .as_f64()
            .map_or_else(|| value.to_string(), oxyaml_syntax::number_to_string),
        _ => value.to_string(),
    }
}

fn completion_documentation(
    markdown: Option<&str>,
    description: Option<&str>,
    markdown_support: bool,
) -> Value {
    if markdown_support && let Some(markdown) = markdown.filter(|text| !text.is_empty()) {
        return json!({"kind": "markdown", "value": markdown});
    }
    json!(description.unwrap_or_default())
}

pub(super) fn schema_type_name(
    schema: &Schema,
    schema_ref: SchemaRef,
    closest_title: Option<&str>,
) -> Option<String> {
    let node = schema.node(schema_ref);
    if let Some(title) = node.get_str("title").filter(|title| !title.is_empty()) {
        return Some(title.to_owned());
    }
    if let Some(reference) = ["$id", "$ref", "_$ref"]
        .into_iter()
        .find_map(|key| node.get_str(key).filter(|s| !s.is_empty()))
    {
        let name = reference.rsplit('/').next().unwrap_or_default();
        let name = name.strip_suffix(".schema.json").unwrap_or(name);
        return Some(
            if name.is_empty() {
                "typeNotFound"
            } else {
                name
            }
            .to_owned(),
        );
    }
    if let Some(Val::Str(kind)) = node.get("type") {
        if let Some(title) = closest_title
            && !title.is_empty()
        {
            return Some(format!("{kind}({title})"));
        }
        return Some(kind.to_string());
    }
    if let Some(Val::Arr(types)) = node.get("type") {
        return Some(
            schema
                .items(*types)
                .iter()
                .filter_map(Val::as_str)
                .collect::<Vec<_>>()
                .join(" | "),
        );
    }
    closest_title
        .filter(|title| !title.is_empty())
        .map(str::to_owned)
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

fn number_as_usize(value: &Val) -> Option<usize> {
    let Val::Num(value) = value else {
        return None;
    };
    value.as_u64().and_then(|value| usize::try_from(value).ok())
}

fn truthy(value: Option<&Val>) -> bool {
    value.is_some_and(Val::truthy)
}

fn deduplicate(items: Vec<Value>) -> Vec<Value> {
    let mut unique = Vec::with_capacity(items.len());
    for item in items {
        if unique.iter().any(|existing: &Value| {
            existing["label"] == item["label"]
                && existing["insertText"] == item["insertText"]
                && existing["kind"] == item["kind"]
        }) {
            continue;
        }
        unique.push(item);
    }
    unique
}
