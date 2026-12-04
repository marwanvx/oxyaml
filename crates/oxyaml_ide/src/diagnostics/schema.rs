//! `getSchemaDiagnostics` of `yamlValidation.js`: the schema's own problems (`addSchemaProblem`) or, when it loaded, the
//! validator's problems for one document.

use std::collections::HashMap;

use oxyaml_schema::{
    Problem, ProblemData, ResolveError, ResolvedSchema, Severity as ProblemSeverity,
    ValidationOptions, ValidationReplay, Validator,
};
use oxyaml_syntax::{AstKind, JsValue, YamlDocument};
use serde_json::{Value, json};

use super::cache::Revision;
use super::positions::Positions;
use super::{Diagnostic, DiagnosticCode, Range, Related, SOURCE, Severity};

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
    /// Whether the association came from `resolveCustomSchema`, which preserves errors on selected `schemaSequence` items.
    pub include_errors_for_sequence: bool,
    /// `YAMLDocument.isKubernetes`: the file is a Kubernetes association or the document's modeline names a Kubernetes schema.
    pub is_kubernetes: bool,
}

/// The schemas of one file: what `getSchemaForResource` found for each of its YAML documents (in order; a missing
/// entry is no schema) and whether the file is a Kubernetes association (`isKubernetesAssociatedDocument`).
#[derive(Clone, Default, Debug)]
pub struct FileSchemas<'a> {
    pub documents: Vec<Option<SchemaInput<'a>>>,
    pub kubernetes: bool,
}

type ValidatorKey = (usize, bool, Option<usize>);

/// The validators of a file, one per schema (and Kubernetes flag): yls keeps their state between the documents.
#[derive(Default)]
pub(super) struct Validators<'a>(Vec<(ValidatorKey, Validator<'a>)>);

/// Which validator (and so which shared state) a document uses.
fn validator_key(input: &SchemaInput<'_>, document_index: usize) -> Option<ValidatorKey> {
    let resolved = input.resolved.ok()?;
    let sequence_index = resolved
        .schema
        .sequence_item(document_index)
        .map(|_| document_index);
    Some((
        std::ptr::from_ref(resolved).addr(),
        input.is_kubernetes,
        sequence_index,
    ))
}

impl<'a> Validators<'a> {
    pub(super) fn of(
        &mut self,
        input: &SchemaInput<'a>,
        document_index: usize,
    ) -> Option<&mut Validator<'a>> {
        let key = validator_key(input, document_index)?;
        let at = if let Some(at) = self.0.iter().position(|(k, _)| *k == key) {
            at
        } else {
            self.0.push((key, input.validator(document_index)?));
            self.0.len() - 1
        };
        self.0.get_mut(at).map(|(_, validator)| validator)
    }
}

/// Fewer following documents than this are not worth the threads.
const MIN_AHEAD: usize = 32;

/// Validates the documents after the current one in parallel (`Validator::validate_ahead`), which pays off on a file
/// of many documents that no earlier version validated. The results are replayed in order, so they are exactly what
/// the sequential loop would have found.
pub(super) struct Ahead<'a> {
    documents: &'a [std::sync::Arc<YamlDocument>],
    inputs: &'a [Option<SchemaInput<'a>>],
    enabled: bool,
    found: HashMap<usize, (Vec<Problem>, ValidationReplay)>,
}

impl<'a> Ahead<'a> {
    pub(super) fn new(
        documents: &'a [std::sync::Arc<YamlDocument>],
        inputs: &'a [Option<SchemaInput<'a>>],
        enabled: bool,
    ) -> Self {
        Self {
            documents,
            inputs,
            enabled: enabled && documents.len() > MIN_AHEAD,
            found: HashMap::new(),
        }
    }

    /// `validate_recorded` for document `index`: from the parallel results when they still apply.
    pub(super) fn problems(
        &mut self,
        validator: &mut Validator<'_>,
        index: usize,
    ) -> (Vec<Problem>, Option<ValidationReplay>) {
        if let Some((problems, replay)) = self.found.remove(&index)
            && validator.reuse_validation(&replay)
        {
            return (problems, Some(replay));
        }
        let out = validator.validate_recorded(&self.documents[index].ast);
        if self.enabled && out.1.is_some() {
            self.fill(validator, index);
        }
        out
    }

    /// Validates the run of documents after `index` that use the same validator.
    fn fill(&mut self, validator: &Validator<'_>, index: usize) {
        self.found.clear();
        let Some(key) = self.inputs[index]
            .as_ref()
            .and_then(|input| validator_key(input, index))
        else {
            return;
        };
        let run = (index + 1..self.documents.len())
            .take_while(|&at| {
                let document = &self.documents[at];
                document.errors.is_empty()
                    && document.warnings.is_empty()
                    && self.inputs[at].as_ref().is_some_and(|input| {
                        input
                            .resolved
                            .is_ok_and(|resolved| resolved.errors.is_empty())
                            && validator_key(input, at) == Some(key)
                    })
            })
            .count();
        if run < MIN_AHEAD {
            return;
        }
        let asts: Vec<_> = self.documents[index + 1..=index + run]
            .iter()
            .map(|document| &document.ast)
            .collect();
        for (offset, found) in validator.validate_ahead(&asts).into_iter().enumerate() {
            if let Some(found) = found {
                self.found.insert(index + 1 + offset, found);
            }
        }
    }
}

impl<'a> SchemaInput<'a> {
    fn validator(&self, document_index: usize) -> Option<Validator<'a>> {
        let resolved = self.resolved.ok()?;
        Some(
            Validator::new(
                &resolved.schema,
                ValidationOptions {
                    is_kubernetes: self.is_kubernetes,
                    disable_additional_properties: self.disable_additional_properties,
                },
            )
            .with_root_url(self.url)
            .with_uri(self.uri)
            .with_sequence_index(document_index),
        )
    }

    /// `getSchemaDiagnostics` for one document; `None` when the schema's resolution threw.
    pub(super) fn diagnostics(
        &self,
        document: &YamlDocument,
        document_index: usize,
        validator: Option<&mut Validator<'_>>,
        positions: &Positions<'_>,
        cache: Option<&mut Revision<'_>>,
        ahead: &mut Ahead<'_>,
    ) -> Option<Vec<Diagnostic>> {
        let resolved = self.resolved.ok()?;
        let selected = resolved.schema.sequence_item(document_index).is_some();
        if (!selected || self.include_errors_for_sequence)
            && let Some(error) = resolved.errors.first()
        {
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
        let problems = match cache {
            Some(cache) => {
                cache.problems(document, self, document_index, resolved, validator, ahead)
            }
            None => ahead.problems(validator, document_index).0,
        };
        Some(
            problems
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
                    code: DiagnosticCode::Number(problem.code),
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
        code: DiagnosticCode::Number(code),
        source: SOURCE.into(),
        tags: Vec::new(),
        related,
        data: None,
    }]
}
