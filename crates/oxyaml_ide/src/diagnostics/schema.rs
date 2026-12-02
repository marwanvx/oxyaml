//! `getSchemaDiagnostics` of `yamlValidation.js`: the schema's own problems (`addSchemaProblem`) or, when it loaded, the
//! validator's problems for one document.

use oxyaml_schema::{
    ProblemData, ResolveError, ResolvedSchema, Severity as ProblemSeverity, ValidationOptions,
    Validator,
};
use oxyaml_syntax::{AstKind, JsValue, YamlDocument};
use serde_json::{Value, json};

use super::positions::Positions;
use super::{Diagnostic, Range, Related, SOURCE, Severity};

/// What `getSchemaForResource` found for a file: the resolved schema (or the exception its resolution threw) and the
/// facts `finalizeResolvedSchema` and the document options add.
#[derive(Clone, Copy, Debug)]
pub struct SchemaInput<'a> {
    pub resolved: Result<&'a ResolvedSchema, &'a ResolveError>,
    /// `schemaHandle.uri`: becomes `schema.url`, the source of problems of schemas without a title.
    pub url: &'a str,
    /// `yamlDocument.uri`, the file's URI.
    pub uri: &'a str,
    /// `yaml.disableAdditionalProperties`.
    pub disable_additional_properties: bool,
}

impl SchemaInput<'_> {
    /// One validator per file: yls keeps its per-schema state between the documents of a file.
    pub(super) fn validator(&self) -> Option<Validator<'_>> {
        let resolved = self.resolved.ok()?;
        Some(
            Validator::new(
                &resolved.schema,
                ValidationOptions {
                    is_kubernetes: false,
                    disable_additional_properties: self.disable_additional_properties,
                },
            )
            .with_root_url(self.url)
            .with_uri(self.uri),
        )
    }

    /// `getSchemaDiagnostics` for one document; `None` when the schema's resolution threw.
    pub(super) fn diagnostics(
        &self,
        document: &YamlDocument,
        validator: Option<&mut Validator<'_>>,
        positions: &Positions<'_>,
    ) -> Option<Vec<Diagnostic>> {
        let resolved = self.resolved.ok()?;
        if let Some(error) = resolved.errors.first() {
            return Some(schema_problem(
                document,
                positions,
                error.message.clone(),
                error.code,
                error.related_uri.as_ref().map(|uri| Related {
                    uri: uri.clone(),
                    message: error.message.clone(),
                }),
            ));
        }
        let validator = validator?;
        Some(
            validator
                .validate(&document.ast)
                .into_iter()
                .map(|problem| Diagnostic {
                    range: Range {
                        start: positions.position_at(usize::from(problem.range.start())),
                        end: positions.position_at(usize::from(problem.range.end())),
                    },
                    message: problem.message,
                    severity: match problem.severity {
                        ProblemSeverity::Error => Severity::Error,
                        ProblemSeverity::Warning => Severity::Warning,
                    },
                    code: problem.code,
                    source: problem.source.into(),
                    tags: Vec::new(),
                    related: None,
                    data: Some(data_json(&problem.schema_uri, problem.data)),
                })
                .collect(),
        )
    }
}

/// `{ schemaUri: p.schemaUri, ...p.data }`.
fn data_json(schema_uri: &[String], data: ProblemData) -> Value {
    match data {
        ProblemData::None => json!({"schemaUri": schema_uri}),
        ProblemData::Values(values) => json!({"schemaUri": schema_uri, "values": values}),
        ProblemData::Properties(properties) => {
            json!({"schemaUri": schema_uri, "properties": properties})
        }
    }
}

/// `addSchemaProblem`: a warning on the value of a leading `$schema` property, else on the first character of the root.
fn schema_problem(
    document: &YamlDocument,
    positions: &Positions<'_>,
    message: String,
    code: u32,
    related: Option<Related>,
) -> Vec<Diagnostic> {
    let ast = &document.ast;
    let Some(root) = ast.root() else {
        return Vec::new();
    };
    let root = ast.node(root);
    let first_property = match &root.kind {
        AstKind::Object { properties } => properties.first().map(|id| ast.node(*id)),
        _ => None,
    };
    let named = first_property.and_then(|property| {
        let AstKind::Property {
            key: Some(key),
            value,
        } = property.kind
        else {
            return None;
        };
        let is_schema_key = matches!(
            ast.node(key).kind.js_value(),
            Some(JsValue::String(ref text)) if text == "$schema"
        );
        // `property.valueNode || property`
        is_schema_key.then(|| value.map_or(property, |value| ast.node(value)))
    });
    let (start, end) = match named {
        Some(node) => (usize::from(node.offset), usize::from(node.end())),
        None => (usize::from(root.offset), usize::from(root.offset) + 1),
    };
    vec![Diagnostic {
        range: Range {
            start: positions.position_at(start),
            end: positions.position_at(end),
        },
        message,
        severity: Severity::Warning,
        code,
        source: SOURCE.into(),
        tags: Vec::new(),
        related,
        data: None,
    }]
}
