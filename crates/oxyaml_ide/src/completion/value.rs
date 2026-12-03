//! Value and standalone snippet proposals from yls's yamlCompletion.ts.

use std::{collections::HashSet, fmt::Write as _};

use oxyaml_schema::{Schema, SchemaMatch, SchemaNode, SchemaRef, Val};
use oxyaml_syntax::{Ast, CustomTag, NodeKind, Source, json_stringify};
use serde_json::{Value, json};

use super::context::{ValueTarget, same_source};
use super::insert_text::{
    SnippetSettings, SnippetStringifier, array_snippet_entries, get_insert_text_for_object,
    get_insert_text_for_value, js_value_as_string,
};
use super::property::{Collector, schema_type_name, snippet_markdown};
use crate::yaml_scalar::to_yaml_string_scalar;

#[derive(Default)]
pub(super) struct ValueTypes {
    boolean: bool,
    null: bool,
}

/// `YamlCompletion.getValueCompletions`, including tuple selection and fallback property schemas.
#[allow(
    clippy::too_many_arguments,
    reason = "shares the prepared AST and schema matches with key completion"
)]
pub(super) fn get_value_completions(
    schema: &Schema,
    root: &Val,
    ast: &Ast,
    sources: &[Source<'_>],
    target: ValueTarget<'_>,
    matching_schemas: &[SchemaMatch],
    offset: usize,
    ignore_scalars: bool,
    collector: &mut Collector<'_>,
) {
    let mut types = ValueTypes::default();
    let (node, key) = match target {
        ValueTarget::None => return,
        ValueTarget::Root => {
            if let Val::Obj(root) = root {
                collector.add_schema_value_completions(schema, *root, &mut types, false, false);
            }
            return;
        }
        ValueTarget::Node { node, key } => (node, key),
    };
    for matched in matching_schemas {
        if collector.halted {
            return;
        }
        let Some(reference) = matched.schema else {
            continue;
        };
        if matched.inverted
            || !same_source(
                sources[ast.node(matched.node).source.index()],
                Source::Node(node),
            )
        {
            continue;
        }
        let section = schema.node(reference);
        if let Some(items) = section.get("items").filter(|items| items.truthy()) {
            collector.collect_default_snippets(
                schema,
                reference,
                SnippetSettings {
                    new_line_first: false,
                    indent_first_object: false,
                    should_indent_with_tab: false,
                },
                0,
            );
            if let NodeKind::Seq(seq) = &node.kind {
                match items {
                    Val::Arr(items) => {
                        let index = seq
                            .items
                            .iter()
                            .rposition(|node| usize::from(node.range.start) <= offset)
                            .unwrap_or(0);
                        if let Some(Val::Obj(item)) = schema.items(*items).get(index) {
                            collector.add_schema_value_completions(
                                schema, *item, &mut types, false, false,
                            );
                        }
                    }
                    Val::Obj(item) => {
                        let item_node = schema.node(*item);
                        let add_array_item =
                            item_node.get_str("type") == Some("object") || is_composite(&item_node);
                        collector.add_schema_value_completions(
                            schema,
                            *item,
                            &mut types,
                            ignore_scalars,
                            add_array_item,
                        );
                    }
                    _ => {}
                }
            }
        }
        if let Some(Val::Obj(properties)) = section.get("properties")
            && let Some(Val::Obj(property)) = schema
                .node(*properties)
                .get(key.as_deref().unwrap_or("null"))
        {
            collector.add_schema_value_completions(
                schema,
                *property,
                &mut types,
                ignore_scalars,
                false,
            );
        }
        if let Some(Val::Obj(additional)) = section.get("additionalProperties") {
            collector.add_schema_value_completions(
                schema,
                *additional,
                &mut types,
                ignore_scalars,
                false,
            );
        }
    }
    if types.boolean {
        collector.add_boolean_value_completion(true);
        collector.add_boolean_value_completion(false);
    }
    if types.null {
        collector.add_null_value_completion();
    }
}

impl Collector<'_> {
    /// `YamlCompletion.addSchemaValueCompletions`.
    pub(super) fn add_schema_value_completions(
        &mut self,
        schema: &Schema,
        reference: SchemaRef,
        types: &mut ValueTypes,
        ignore_scalars: bool,
        add_array_item: bool,
    ) {
        let mut path = HashSet::new();
        let mut budget = oxyaml_schema::MAX_STEPS;
        self.add_schema_value_branch(
            schema,
            reference,
            types,
            ignore_scalars,
            add_array_item,
            &mut path,
            &mut budget,
        );
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "tracks the branch path and work budget"
    )]
    fn add_schema_value_branch(
        &mut self,
        schema: &Schema,
        reference: SchemaRef,
        types: &mut ValueTypes,
        ignore_scalars: bool,
        add_array_item: bool,
        path: &mut HashSet<SchemaRef>,
        budget: &mut u64,
    ) {
        if self.halted
            || *budget == 0
            || path.len() >= oxyaml_syntax::MAX_DEPTH
            || !path.insert(reference)
        {
            return;
        }
        *budget -= 1;
        let section = schema.node(reference);
        self.add_enum_value_completions(schema, reference, ignore_scalars);
        self.add_default_value_completions(schema, reference);
        types.collect(schema, &section);
        if add_array_item && !is_composite(&section) {
            self.add_array_item_value_completion(schema, reference);
        }
        for keyword in ["allOf", "anyOf", "oneOf"] {
            if let Some(Val::Arr(branches)) = section.get(keyword) {
                for branch in schema.items(*branches) {
                    if *budget == 0 {
                        break;
                    }
                    if let Val::Obj(branch) = branch {
                        self.add_schema_value_branch(
                            schema,
                            *branch,
                            types,
                            ignore_scalars,
                            add_array_item,
                            path,
                            budget,
                        );
                    }
                }
            }
        }
        path.remove(&reference);
    }

    /// `YamlCompletion.addEnumValueCompletions`.
    fn add_enum_value_completions(
        &mut self,
        schema: &Schema,
        reference: SchemaRef,
        ignore_scalars: bool,
    ) {
        let section = schema.node(reference);
        let doc = self.value_documentation(&section);
        let kind = type_name(schema, section.get("type"));
        let should_offer = |value: &Val| !ignore_scalars || is_object(value);
        if let Some(value) = section.get("const").filter(|value| should_offer(value)) {
            let item = self.schema_value_item(schema, value, kind, doc.clone(), 0, false);
            self.add(item, false);
        }
        if let Some(Val::Arr(values)) = section.get("enum") {
            for (index, value) in schema.items(*values).iter().enumerate() {
                if self.halted {
                    return;
                }
                if !should_offer(value) {
                    continue;
                }
                let markdown =
                    array_element(schema, section.get("markdownEnumDescriptions"), index);
                let description = array_element(schema, section.get("enumDescriptions"), index);
                let documentation = if self.options.markdown_support && markdown.is_some() {
                    markdown_item(markdown.and_then(Val::as_str))
                } else if let Some(description) = description {
                    json!(description.as_str())
                } else {
                    doc.clone()
                };
                let item = self.schema_value_item(schema, value, kind, documentation, 0, false);
                self.add(item, false);
            }
        }
    }

    /// `YamlCompletion.addDefaultValueCompletions`.
    fn add_default_value_completions(&mut self, schema: &Schema, mut reference: SchemaRef) {
        let mut seen = HashSet::new();
        for array_depth in 0..oxyaml_syntax::MAX_DEPTH {
            if self.halted || !seen.insert(reference) {
                break;
            }
            let section = schema.node(reference);
            let name = type_name(schema, section.get("type"));
            let default = section.get("default");
            if let Some(value) = default {
                let item =
                    self.schema_value_item(schema, value, name, Value::Null, array_depth, true);
                self.add(item, false);
            }
            let examples = if let Some(Val::Arr(examples)) = section.get("examples") {
                schema.items(*examples)
            } else {
                &[]
            };
            for example in examples {
                let item =
                    self.schema_value_item(schema, example, name, Value::Null, array_depth, false);
                self.add(item, false);
            }
            self.collect_default_snippets(schema, reference, SnippetSettings::VALUE, 0);
            if default.is_some() || !examples.is_empty() {
                break;
            }
            let Some(Val::Obj(item)) = section.get("items") else {
                break;
            };
            reference = *item;
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "common fields for enum, const, example and default items"
    )]
    fn schema_value_item(
        &self,
        schema: &Schema,
        value: &Val,
        mut name: Option<&str>,
        documentation: Value,
        array_depth: usize,
        default: bool,
    ) -> Value {
        let label = if default && (array_depth > 0 || is_object(value)) {
            "Default value".to_owned()
        } else if array_depth > 0 {
            wrap_array(&schema.stringify_value(value), array_depth)
        } else {
            match value {
                Val::Arr(_) => schema.stringify_value(value),
                Val::Str(value) => to_yaml_string_scalar(value, self.options.single_quote),
                _ => js_value_as_string(schema, value),
            }
        };
        let text = if array_depth > 0 {
            name = Some("array");
            let element = if array_depth > 1 && matches!(value, Val::Null) {
                String::new()
            } else {
                js_value_as_string(schema, value)
            };
            format!("\n{}- ${{1:{element}}}\n", self.options.indentation)
        } else {
            get_insert_text_for_value(schema, value, name, self.insert_options())
        };
        let mut item = value_item(suggestion_kind(name), &label, &text, documentation);
        if default {
            item["detail"] = json!("Default value");
        }
        item
    }

    /// `YamlCompletion.collectDefaultSnippets` handles structured bodies and raw snippet text separately.
    pub(super) fn collect_default_snippets(
        &mut self,
        schema: &Schema,
        reference: SchemaRef,
        settings: SnippetSettings,
        array_depth: usize,
    ) {
        let section = schema.node(reference);
        let Some(Val::Arr(snippets)) = section.get("defaultSnippets") else {
            return;
        };
        for snippet in schema.items(*snippets) {
            if self.halted {
                return;
            }
            let Val::Obj(snippet) = snippet else {
                continue;
            };
            let snippet = schema.node(*snippet);
            let mut name = type_name(schema, section.get("type"));
            let explicit_label = snippet.get_str("label").filter(|label| !label.is_empty());
            let (label, text, filter_text) = if let Some(body) = snippet.get("body") {
                let stringifier = SnippetStringifier {
                    schema,
                    indentation: self.options.indentation,
                    settings,
                    existing: &self.existing,
                };
                let array_root = array_depth == 0
                    && snippet
                        .get_str("type")
                        .filter(|name| !name.is_empty())
                        .or(section.get_str("type"))
                        == Some("array");
                if array_root && matches!(body, Val::Null) {
                    self.halted = true;
                    return;
                }
                let Some((text, label)) =
                    snippet_body(&stringifier, body, explicit_label, array_root)
                else {
                    self.halted = true;
                    return;
                };
                if text.is_empty() && (array_root || body.truthy()) {
                    continue;
                }
                (label, text, None)
            } else if let Some(body) = snippet.get_str("bodyText") {
                let text = snippet_body_text(body, array_depth, self.options.indentation);
                if array_depth > 0 {
                    name = Some("array");
                }
                let label = explicit_label.unwrap_or(&text).to_owned();
                let filter = text.replace('\n', "");
                (label, text, Some(filter))
            } else {
                continue;
            };
            let mut item = value_item(
                suggestion_kind(name),
                &label,
                &text,
                self.value_documentation(&snippet),
            );
            if let Some(Val::Num(kind)) = snippet.get("suggestionKind").filter(|kind| kind.truthy())
            {
                item["kind"] = json!(kind);
            }
            if let Some(sort_text) = snippet
                .get_str("sortText")
                .filter(|text| !text.is_empty())
                .or_else(|| snippet.get_str("label"))
            {
                item["sortText"] = json!(sort_text);
            }
            if let Some(filter_text) = filter_text {
                item["filterText"] = json!(filter_text);
            }
            self.add(item, false);
        }
    }

    /// `YamlCompletion.addArrayItemValueCompletion`.
    pub(super) fn add_array_item_value_completion(
        &mut self,
        schema: &Schema,
        reference: SchemaRef,
    ) {
        let section = schema.node(reference);
        let type_title = schema_type_name(schema, reference, section.get_str("closestTitle"));
        let skeleton = get_insert_text_for_object(
            schema,
            reference,
            "",
            self.options.indentation,
            1,
            self.insert_options(),
            0,
        );
        let insert_text = format!("- {}", skeleton.text.trim_start());
        let mut description = "Create an item of an array".to_owned();
        if let Some(title) = &type_title {
            let _ = write!(description, " type `{title}`");
        }
        if let Some(detail) = section
            .get_str("description")
            .filter(|text| !text.is_empty())
        {
            let _ = write!(description, " ({detail})");
        }
        let documentation = if self.options.markdown_support {
            json!({"kind": "markdown", "value": format!("{description}\n ```\n{}\n```", snippet_markdown(&insert_text))})
        } else {
            json!(description)
        };
        self.add(
            value_item(
                suggestion_kind(type_name(schema, section.get("type"))),
                &format!(
                    "- (array item) {}",
                    type_title.as_deref().unwrap_or("undefined")
                ),
                &insert_text,
                documentation,
            ),
            false,
        );
    }

    /// `YamlCompletion.getCustomTagValueCompletions` and `addCustomTagValueCompletion`.
    pub(super) fn add_custom_tag_value_completions(&mut self) {
        for tag in CustomTag::from_settings(self.options.custom_tags) {
            self.add(
                value_item(12, &tag.tag, &format!("{} ", tag.tag), json!("")),
                false,
            );
        }
    }

    /// `YamlCompletion.addBooleanValueCompletion`.
    fn add_boolean_value_completion(&mut self, value: bool) {
        let label = if value { "true" } else { "false" };
        self.add(value_item(12, label, label, json!("")), false);
    }

    /// `YamlCompletion.addNullValueCompletion`.
    fn add_null_value_completion(&mut self) {
        self.add(value_item(12, "null", "null", json!("")), false);
    }

    fn value_documentation(&self, section: &SchemaNode<'_>) -> Value {
        if self.options.markdown_support
            && let Some(markdown) = section
                .get_str("markdownDescription")
                .filter(|text| !text.is_empty())
        {
            return markdown_item(Some(markdown));
        }
        json!(section.get_str("description"))
    }
}

impl ValueTypes {
    fn collect(&mut self, schema: &Schema, section: &SchemaNode<'_>) {
        if section.get("const").is_some() || matches!(section.get("enum"), Some(Val::Arr(_))) {
            return;
        }
        let mut add = |name| match name {
            Some("boolean") => self.boolean = true,
            Some("null") => self.null = true,
            _ => {}
        };
        match section.get("type") {
            Some(Val::Arr(types)) => {
                for name in schema.items(*types) {
                    add(name.as_str());
                }
            }
            Some(name) => add(name.as_str()),
            None => {}
        }
    }
}

pub(super) fn is_composite(section: &SchemaNode<'_>) -> bool {
    ["anyOf", "allOf", "oneOf"]
        .iter()
        .any(|key| section.get(key).is_some_and(Val::truthy))
}

fn is_object(value: &Val) -> bool {
    matches!(value, Val::Null | Val::Arr(_) | Val::Obj(_))
}

fn array_element<'a>(schema: &'a Schema, value: Option<&Val>, index: usize) -> Option<&'a Val> {
    let Some(Val::Arr(values)) = value else {
        return None;
    };
    schema.items(*values).get(index)
}

fn type_name<'a>(schema: &'a Schema, value: Option<&'a Val>) -> Option<&'a str> {
    match value? {
        Val::Arr(types) => schema.items(*types).first().and_then(Val::as_str),
        value => value.as_str(),
    }
}

fn suggestion_kind(name: Option<&str>) -> u8 {
    match name {
        Some("object") => 9,
        Some("property") => 10,
        _ => 12,
    }
}

fn value_item(kind: u8, label: &str, text: &str, documentation: Value) -> Value {
    let mut item = json!({
        "kind": kind, "label": label, "insertText": text, "insertTextFormat": 2
    });
    if !documentation.is_null() {
        item["documentation"] = documentation;
    }
    item
}

fn markdown_item(text: Option<&str>) -> Value {
    text.filter(|text| !text.is_empty()).map_or(
        Value::Null,
        |text| json!({"kind": "markdown", "value": text}),
    )
}

fn wrap_array(value: &str, depth: usize) -> String {
    format!("{}{value}{}", "[".repeat(depth), "]".repeat(depth))
}

fn snippet_body(
    stringifier: &SnippetStringifier<'_>,
    body: &Val,
    explicit_label: Option<&str>,
    array_root: bool,
) -> Option<(String, String)> {
    let schema = stringifier.schema;
    if array_root {
        let entries = array_snippet_entries(schema, body);
        let label = explicit_label.map_or_else(
            || {
                let mut label = String::from("{");
                for (index, (key, value)) in entries.iter().enumerate() {
                    if index > 0 {
                        label.push(',');
                    }
                    let _ = write!(
                        label,
                        "{}:{}",
                        json_stringify(key),
                        schema.stringify_value(value)
                    );
                }
                label.push('}');
                snippet_label(&label)
            },
            str::to_owned,
        );
        Some((stringifier.entries(entries)?, label))
    } else {
        let label = explicit_label.map_or_else(
            || snippet_label(&schema.stringify_value(body)),
            str::to_owned,
        );
        Some((stringifier.value(body, 0)?, label))
    }
}

fn snippet_body_text(body: &str, array_depth: usize, indentation: &str) -> String {
    let mut prefix = String::new();
    let mut suffix = String::new();
    let mut indent = String::new();
    for _ in 0..array_depth {
        let _ = writeln!(prefix, "{indent}[");
        let _ = write!(suffix, "\n{indent}]");
        indent.push_str(indentation);
    }
    format!(
        "{prefix}{indent}{}{suffix}",
        body.replace('\n', &format!("\n{indent}"))
    )
}

fn snippet_label(mut text: &str) -> String {
    let mut label = String::with_capacity(text.len());
    while let Some((prefix, remaining)) = text.split_once('$') {
        label.push_str(prefix);
        let after_digits = remaining.trim_start_matches(|ch: char| ch.is_ascii_digit());
        if after_digits.len() < remaining.len() {
            text = after_digits;
            continue;
        }
        if let Some(after_open) = remaining.strip_prefix('{') {
            let after_digits = after_open.trim_start_matches(|ch: char| ch.is_ascii_digit());
            if after_digits.len() < after_open.len()
                && let Some(after_colon) = after_digits.strip_prefix(':')
                && let Some((default, suffix)) = after_colon.split_once('}')
                && !default.is_empty()
            {
                label.push_str(default);
                text = suffix;
                continue;
            }
        }
        label.push('$');
        text = remaining;
    }
    label.push_str(text);
    label
}
