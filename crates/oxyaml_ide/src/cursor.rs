//! Shared cursor, document-schema, and schema-match context for completion and hover.

use std::sync::Arc;

use oxyaml_schema::{
    ResolveError, ResolvedSchema, Schema, SchemaMatch, SchemaNode, SchemaRef, Val,
    ValidationOptions, Validator,
};
use oxyaml_syntax::{Ast, LineCol, ParsedFile, TextSize, Version, YamlDocument};
use serde_json::{Value, json};

use crate::doc_text::{Document, Text};
use crate::yaml_scalar::js_value_as_string;

/// Document parsing and formatting options shared by completion and hover.
#[derive(Clone, Copy, Debug)]
pub struct CursorOptions<'a> {
    pub indentation: Option<&'a str>,
    pub yaml_version: Version,
    pub custom_tags: &'a [String],
}

impl Default for CursorOptions<'_> {
    fn default() -> Self {
        Self {
            indentation: None,
            yaml_version: Version::V1_2,
            custom_tags: &[],
        }
    }
}

/// Resolved schema association for the YAML document under the cursor.
#[derive(Clone, Debug)]
pub struct DocumentSchema {
    pub outcome: Arc<Result<ResolvedSchema, ResolveError>>,
    /// `schemaHandle.uri` (`schema.schema.url`), used for `Source: [name](url)` and validation errors.
    pub url: String,
    /// `yamlDocument.uri`.
    pub uri: String,
    pub include_errors_for_sequence: bool,
}

impl DocumentSchema {
    /// Returns the resolved schema and any selected `schemaSequence` item when errors do not block use.
    pub(crate) fn usable(&self, doc_index: usize) -> Option<(&ResolvedSchema, Option<&Val>)> {
        let resolved = self.outcome.as_ref().as_ref().ok()?;
        let selected = resolved.schema.sequence_item(doc_index);
        let blocked =
            (selected.is_none() || self.include_errors_for_sequence) && !resolved.errors.is_empty();
        (!blocked).then_some((resolved, selected))
    }
}

/// The YAML document and byte offset under the cursor.
pub(crate) struct DocumentCursor<'a> {
    pub(crate) text: Text<'a>,
    pub(crate) offset: usize,
    pub(crate) doc_index: usize,
    pub(crate) yaml_doc: &'a YamlDocument,
}

impl<'a> DocumentCursor<'a> {
    pub(crate) fn locate(
        document: Document<'a>,
        file: &'a ParsedFile,
        position: LineCol,
    ) -> Option<Self> {
        let text = Text::new(document);
        let offset = text.offset_at(position);
        let (doc_index, yaml_doc) = match_offset_to_document(offset, file)?;
        Some(Self {
            text,
            offset,
            doc_index,
            yaml_doc,
        })
    }
}

/// Schema matches for the YAML document under the cursor, plus the resolved schema and indentation.
pub(crate) struct SchemaMatches<'a> {
    pub(crate) schema: &'a Schema,
    pub(crate) selected: Option<&'a Val>,
    pub(crate) matches: Vec<SchemaMatch>,
    pub(crate) url: &'a str,
    pub(crate) indentation: Option<&'a str>,
}

impl<'a> SchemaMatches<'a> {
    pub(crate) fn collect(
        schema_input: &'a DocumentSchema,
        doc_index: usize,
        ast: &Ast,
        focus: Option<TextSize>,
        validation: ValidationOptions,
        called_from_autocomplete: bool,
        indentation: Option<&'a str>,
    ) -> Option<Self> {
        let (resolved, selected) = schema_input.usable(doc_index)?;
        let matches = Validator::new(&resolved.schema, validation)
            .with_root_url(&schema_input.url)
            .with_uri(&schema_input.uri)
            .with_sequence_index(doc_index)
            .matching_schemas(ast, focus, None, called_from_autocomplete);
        Some(Self {
            schema: &resolved.schema,
            selected,
            matches,
            url: &schema_input.url,
            indentation,
        })
    }

    /// Non-inverted matches that carry a schema node and satisfy `predicate`.
    pub(crate) fn iter_matching<'b>(
        &'b self,
        mut predicate: impl FnMut(&SchemaMatch) -> bool + 'b,
    ) -> impl Iterator<Item = (SchemaRef, &'b SchemaMatch)> {
        self.matches.iter().filter_map(move |m| {
            let schema_ref = m.schema?;
            (!m.inverted && predicate(m)).then_some((schema_ref, m))
        })
    }
}

/// `matchOffsetToDocument` (`utils/arrUtils.js`).
pub(crate) fn match_offset_to_document(
    offset: usize,
    file: &ParsedFile,
) -> Option<(usize, &YamlDocument)> {
    for (index, doc) in file.documents.iter().enumerate() {
        if usize::from(doc.range.start) <= offset && offset <= usize::from(doc.range.end) {
            return Some((index, doc));
        }
    }
    (file.documents.len() == 1).then(|| (0, file.documents[0].as_ref()))
}

pub(crate) fn truthy_string(schema: &Schema, r: SchemaRef, key: &str) -> Option<String> {
    let val = schema.node(r).get(key)?;
    val.truthy()
        .then(|| js_value_as_string(schema.arena(), val))
}

pub(crate) fn string_array(schema: &Schema, value: Option<&Val>) -> Vec<String> {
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

pub(crate) fn first_type_name<'a>(schema: &'a Schema, value: Option<&'a Val>) -> Option<&'a str> {
    match value? {
        Val::Arr(types) => schema.items(*types).first().and_then(Val::as_str),
        value => value.as_str(),
    }
}

pub(crate) fn non_empty_description<'a>(node: &SchemaNode<'a>) -> Option<&'a str> {
    node.get_str("markdownDescription")
        .filter(|text| !text.is_empty())
        .or_else(|| node.get_str("description"))
        .filter(|text| !text.is_empty())
}

pub(crate) fn markdown_item(text: Option<&str>) -> Value {
    text.filter(|text| !text.is_empty()).map_or(
        Value::Null,
        |text| json!({"kind": "markdown", "value": text}),
    )
}

pub(crate) fn completion_documentation(
    markdown: Option<&str>,
    description: Option<&str>,
    markdown_support: bool,
    empty_fallback: bool,
) -> Value {
    if markdown_support && let Some(markdown) = markdown.filter(|text| !text.is_empty()) {
        return json!({"kind": "markdown", "value": markdown});
    }
    if empty_fallback {
        json!(description.unwrap_or_default())
    } else {
        json!(description)
    }
}
