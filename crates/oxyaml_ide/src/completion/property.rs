//! `getPropertyCompletions` and its parent-skeleton collector from yls `yamlCompletion.js`.

use std::collections::HashMap;

use oxyaml_schema::{Schema, SchemaMatch, SchemaRef, Val};
use oxyaml_syntax::{Ast, AstId, AstKind};
use serde_json::{Value, json};

use super::CompletionOptions;
use super::context::CompletionContext;
use super::insert_text::{
    InsertOptions, get_insert_text_for_property, plain_text_from_snippet, reindex_snippets,
    snippet_escape,
};

struct ParentGroup {
    schema: SchemaRef,
    title: String,
    sort_text: String,
    description: Option<String>,
    indent: String,
    insert_texts: Vec<String>,
}

pub(super) fn get_property_completions(
    schema: &Schema,
    ast: &Ast,
    target: AstId,
    matching_schemas: &[SchemaMatch],
    context: &CompletionContext,
    options: CompletionOptions<'_>,
) -> Vec<Value> {
    let existing = existing_keys(
        ast,
        target,
        context.synthetic_key.as_deref(),
        context.current_property_key.as_deref(),
    );
    let object_count = existing.len().saturating_add(usize::from(
        context.current_property_key.is_some() || context.synthetic_key.is_some(),
    ));
    let only_whitespace = context.line_content.trim().is_empty();
    let sequence_parent = ast
        .node(target)
        .parent
        .is_some_and(|parent| matches!(ast.node(parent).kind, AstKind::Array { .. }));
    let indent_compensation = if sequence_parent && object_count <= 1 && !only_whitespace {
        format!(
            "{}{}",
            context.sequence_indent_compensation, context.array_prefix_indentation
        )
    } else {
        String::new()
    };
    let insert_options = InsertOptions {
        indentation: options.indentation,
        single_quote: options.single_quote,
        disable_default_properties: options.disable_default_properties,
    };
    let mut items = Vec::new();
    let mut proposed = HashMap::new();
    let mut parents: Vec<ParentGroup> = Vec::new();
    let one_of_schema_matches = one_of_schema_matches(schema, matching_schemas);
    let use_original_node =
        context.line_content.trim().is_empty() && context.synthetic_key.is_none();
    let match_original = use_original_node
        && context.original_node.is_some_and(|original_node| {
            matching_schemas.iter().any(|matching| {
                matching.node == original_node
                    && matching.schema.is_some_and(|schema_ref| {
                        matches!(schema.node(schema_ref).get("properties"), Some(Val::Obj(_)))
                    })
            })
        });
    for matching in matching_schemas {
        let matches_completion_node = if !use_original_node {
            matching.node == target
        } else {
            let original_node = context.original_node;
            (matching.node == target && !match_original)
                || (!context.has_colon
                    && (Some(matching.node) == original_node
                        || original_node.is_some_and(|original| {
                            ast.node(matching.node).parent == Some(original)
                        })))
        };
        if !matches_completion_node || matching.inverted {
            continue;
        }
        let Some(schema_ref) = matching.schema else {
            continue;
        };
        let schema_node = schema.node(schema_ref);
        let Some(Val::Obj(properties)) = schema_node.get("properties") else {
            if schema_node.get_str("type") == Some("object")
                && !matches!(
                    schema_node.get("additionalProperties"),
                    Some(Val::Bool(false))
                )
            {
                add_property_names(
                    schema,
                    schema_node.get("propertyNames"),
                    &existing,
                    context,
                    options,
                    &mut items,
                    &mut proposed,
                    one_of_schema_matches,
                );
            }
            continue;
        };
        let property_keys = schema.node(*properties).keys();
        let required = string_array(schema, schema_node.get("required"));
        let max_properties = schema_node.get("maxProperties").and_then(number_as_usize);
        if max_properties
            .is_some_and(|max| object_count > max || (object_count == max && only_whitespace))
        {
            continue;
        }

        for key in property_keys {
            if existing.iter().any(|existing| existing == key.as_ref()) {
                continue;
            }
            let Some(Val::Obj(property_ref)) = schema.node(*properties).get(&key) else {
                continue;
            };
            let property_node = schema.node(*property_ref);
            if truthy(property_node.get("deprecationMessage"))
                || truthy(property_node.get("doNotSuggest"))
            {
                continue;
            }
            let is_required = required.iter().any(|required| required == key.as_ref());
            let insert_text = get_insert_text_for_property(
                schema,
                &key,
                Some(*property_ref),
                "",
                &format!("{indent_compensation}{}", options.indentation),
                is_required,
                insert_options,
            );
            let documentation = completion_documentation(
                property_node.get_str("markdownDescription"),
                property_node.get_str("description"),
                options.markdown_support,
            );
            let omit_regular = options.parent_skeleton_selected_first
                && context.empty_node
                && !required.is_empty();
            if !omit_regular {
                let mut regular_insert_text =
                    if key.starts_with(&context.existing_key_text) && context.has_colon {
                        key.to_string()
                    } else {
                        insert_text.clone()
                    };
                if regular_insert_text.ends_with("$1") {
                    regular_insert_text.truncate(regular_insert_text.len().saturating_sub(2));
                }
                regular_insert_text.insert_str(0, &context.array_prefix_indentation);
                let item = item_json(
                    key.to_string(),
                    regular_insert_text,
                    10,
                    documentation.clone(),
                    context,
                    options.snippet_support,
                );
                collect_completion_item(&mut items, &mut proposed, item, one_of_schema_matches);
            }

            if is_required {
                let schema_type_name =
                    schema_type_name(schema, schema_ref, matching.closest_title.as_deref());
                let title = schema_type_name
                    .as_deref()
                    .unwrap_or(key.as_ref())
                    .to_owned();
                let sort_text = format!("_{}", schema_type_name.as_deref().unwrap_or("undefined"));
                let description = schema_node
                    .get_str("markdownDescription")
                    .or_else(|| schema_node.get_str("description"))
                    .map(str::to_owned);
                if let Some(parent) = parents
                    .iter_mut()
                    .find(|parent| parent.schema == schema_ref)
                {
                    if !parent.insert_texts.contains(&insert_text) {
                        parent.insert_texts.push(insert_text);
                    }
                } else {
                    parents.push(ParentGroup {
                        schema: schema_ref,
                        title,
                        sort_text,
                        description,
                        indent: indent_compensation.clone(),
                        insert_texts: vec![insert_text],
                    });
                }
            }
        }

        if schema_node.get_str("type") == Some("object")
            && !matches!(
                schema_node.get("additionalProperties"),
                Some(Val::Bool(false))
            )
        {
            add_property_names(
                schema,
                schema_node.get("propertyNames"),
                &existing,
                context,
                options,
                &mut items,
                &mut proposed,
                one_of_schema_matches,
            );
        }
    }

    for parent in parents {
        let mut offset = 0;
        let mut pieces = Vec::with_capacity(parent.insert_texts.len());
        for text in parent.insert_texts {
            let (reindexed, max_index) = reindex_snippets(&text, offset);
            offset = offset.saturating_add(max_index);
            pieces.push(reindexed);
        }
        let mut insert_text = pieces.join(&format!("\n{}", parent.indent));
        if insert_text.ends_with("$1") {
            insert_text.truncate(insert_text.len().saturating_sub(2));
        }
        insert_text.insert_str(0, &context.array_prefix_indentation);
        let markdown = plain_text_from_snippet(&insert_text);
        let mut documentation = parent
            .description
            .map_or_else(String::new, |value| format!("{value}\n\n----\n\n"));
        documentation.push_str(&format!("```yaml\n{}{}\n```", parent.indent, markdown));
        let mut item = item_json(
            parent.title.clone(),
            insert_text,
            7,
            json!({"kind": "markdown", "value": documentation}),
            context,
            options.snippet_support,
        );
        item["sortText"] = json!(parent.sort_text);
        items.push(item);
    }

    deduplicate(items)
}

fn existing_keys(
    ast: &Ast,
    object: AstId,
    synthetic: Option<&str>,
    current: Option<&str>,
) -> Vec<String> {
    let AstKind::Object { properties } = &ast.node(object).kind else {
        return Vec::new();
    };
    properties
        .iter()
        .filter_map(|property| {
            let AstKind::Property { key: Some(key), .. } = ast.node(*property).kind else {
                return None;
            };
            let AstKind::String(value) = &ast.node(key).kind else {
                return None;
            };
            let value = value.to_lossy().into_owned();
            (Some(value.as_str()) != synthetic && Some(value.as_str()) != current).then_some(value)
        })
        .collect()
}

fn add_property_names(
    schema: &Schema,
    property_names: Option<&Val>,
    existing: &[String],
    context: &CompletionContext,
    options: CompletionOptions<'_>,
    items: &mut Vec<Value>,
    proposed: &mut HashMap<String, usize>,
    one_of_schema_matches: bool,
) {
    let Some(Val::Obj(property_names)) = property_names else {
        return;
    };
    let names = schema.node(*property_names);
    if truthy(names.get("deprecationMessage")) || truthy(names.get("doNotSuggest")) {
        return;
    }
    let mut candidates = Vec::new();
    if let Some(Val::Str(constant)) = names.get("const") {
        candidates.push(constant.to_string());
    }
    if let Some(Val::Arr(enumeration)) = names.get("enum") {
        candidates.extend(
            schema
                .items(*enumeration)
                .iter()
                .filter_map(Val::as_str)
                .map(str::to_owned),
        );
    }
    let description = names
        .get_str("markdownDescription")
        .or_else(|| names.get_str("description"))
        .unwrap_or_default();
    let documentation = if options.markdown_support && !description.is_empty() {
        json!({"kind": "markdown", "value": description})
    } else {
        json!(description)
    };
    if !candidates.is_empty() {
        for key in candidates {
            if existing.iter().any(|existing| existing == &key) {
                continue;
            }
            let insert_text = format!("{}{}: ", context.array_prefix_indentation, key);
            let item = item_json(
                key.clone(),
                insert_text,
                10,
                documentation.clone(),
                context,
                false,
            );
            collect_completion_item(items, proposed, item, one_of_schema_matches);
        }
    } else {
        let label = names.get_str("title").unwrap_or("property");
        let insert_text = format!("${{1:{}}}: ", snippet_escape(label));
        let mut item = item_json(
            label.to_owned(),
            insert_text,
            10,
            documentation,
            context,
            options.snippet_support,
        );
        if let Some(pattern) = names.get_str("pattern") {
            let base = item["documentation"].as_str().unwrap_or_default();
            item["documentation"] = json!(format!("{base}\n\n**Pattern:** `{pattern}`"));
        }
        collect_completion_item(items, proposed, item, one_of_schema_matches);
    }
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
            items[existing_index]["insertText"] = json!(merged);
            if items[existing_index]["textEdit"].get("newText").is_some() {
                items[existing_index]["textEdit"]["newText"] = json!(merged);
            }
        } else {
            proposed.insert(label, items.len());
            items.push(item.clone());
        }
    }
    let existing = &mut items[existing_index];
    if existing["documentation"].is_null() || existing["documentation"] == json!("") {
        if !item["documentation"].is_null() && item["documentation"] != json!("") {
            existing["documentation"] = item["documentation"].take();
        }
    }
    if existing["detail"].is_null() && !item["detail"].is_null() {
        existing["detail"] = item["detail"].take();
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
    label: String,
    text: String,
    kind: u8,
    documentation: Value,
    context: &CompletionContext,
    snippet_support: bool,
) -> Value {
    let insert_text = if snippet_support {
        text
    } else {
        plain_text_from_snippet(&text)
    };
    json!({
        "label": label,
        "kind": kind,
        "insertText": insert_text,
        "insertTextFormat": if snippet_support { 2 } else { 1 },
        "documentation": documentation,
        "textEdit": {
            "newText": insert_text,
            "range": {
                "start": {"line": context.overwrite_range.start.line, "character": context.overwrite_range.start.col},
                "end": {"line": context.overwrite_range.end.line, "character": context.overwrite_range.end.col}
            }
        }
    })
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

fn schema_type_name(
    schema: &Schema,
    schema_ref: SchemaRef,
    closest_title: Option<&str>,
) -> Option<String> {
    let node = schema.node(schema_ref);
    if let Some(title) = node.get_str("title") {
        return Some(title.to_owned());
    }
    for key in ["$id", "_$ref", "$ref"] {
        if let Some(reference) = node.get_str(key) {
            return Some(
                reference
                    .rsplit(['/', '#'])
                    .find(|part| !part.is_empty())
                    .unwrap_or(reference)
                    .to_owned(),
            );
        }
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
