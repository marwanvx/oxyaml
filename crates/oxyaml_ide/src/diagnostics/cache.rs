use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Weak};

use oxyaml_schema::{Problem, ResolvedSchema, Schema, ValidationReplay, Validator};
use oxyaml_syntax::{Directives, TextRange, TextSize, YamlDocument, ast::is_last_line_empty};

use super::schema::Ahead;
use super::{Document, SchemaInput};

/// Reusable schema problems and their validator effects from one version of a file.
#[derive(Debug, Default)]
pub struct ValidationCache {
    entries: HashMap<u64, Arc<Entry>>,
    blank_last_line: bool,
}

#[derive(Debug)]
struct Entry {
    text: Box<str>,
    schema: Weak<Schema>,
    url: Box<str>,
    index: Option<usize>,
    kubernetes: bool,
    start_column: usize,
    directives: Directives,
    problems: Vec<Problem>,
    replay: ValidationReplay,
}

pub(super) struct Revision<'a> {
    document: Document<'a>,
    previous: Option<&'a ValidationCache>,
    pub(super) next: ValidationCache,
}

impl<'a> Revision<'a> {
    pub(super) fn new(document: Document<'a>, previous: Option<&'a ValidationCache>) -> Self {
        let blank_last_line = is_last_line_empty(document.text);
        Self {
            document,
            previous: previous.filter(|cache| cache.blank_last_line == blank_last_line),
            next: ValidationCache {
                blank_last_line,
                ..ValidationCache::default()
            },
        }
    }

    /// No earlier version to reuse: every document will be validated.
    pub(super) fn is_fresh(&self) -> bool {
        self.previous.is_none()
    }

    pub(super) fn problems(
        &mut self,
        doc: &YamlDocument,
        input: &SchemaInput<'_>,
        index: usize,
        resolved: &ResolvedSchema,
        validator: &mut Validator<'_>,
        ahead: &mut Ahead<'_>,
    ) -> Vec<Problem> {
        let start = usize::from(doc.range.start);
        let range = start..usize::from(doc.range.end);
        let Some(text) =
            self.document.text.get(range).filter(|text| {
                !text.is_empty() && doc.errors.is_empty() && doc.warnings.is_empty()
            })
        else {
            return validator.validate(&doc.ast);
        };
        let document_index = index;
        let index = resolved.schema.sequence_item(index).map(|_| index);
        let start_column = start - self.document.line_index.raw_line_start(start).1;
        let schema = Arc::as_ptr(&resolved.schema);
        let mut hash = DefaultHasher::new();
        (
            text,
            schema,
            input.url,
            index,
            input.is_kubernetes,
            start_column,
        )
            .hash(&mut hash);
        let hash = hash.finish();
        if let Some(entry) = self.previous.and_then(|cache| cache.entries.get(&hash))
            && entry.text.as_ref() == text
            && entry.schema.as_ptr() == schema
            && entry.url.as_ref() == input.url
            && entry.index == index
            && entry.kubernetes == input.is_kubernetes
            && entry.start_column == start_column
            && entry.directives == doc.directives
            && validator.reuse_validation(&entry.replay)
        {
            let problems = entry
                .problems
                .iter()
                .cloned()
                .map(|mut problem| {
                    problem.range += doc.range.start;
                    problem
                })
                .collect();
            self.next.entries.insert(hash, Arc::clone(entry));
            return problems;
        }
        let (problems, replay) = ahead.problems(validator, document_index);
        if let Some(replay) = replay
            && problems
                .iter()
                .all(|p| p.range.start() >= doc.range.start && p.range.end() <= doc.range.end)
        {
            self.next.entries.insert(
                hash,
                Arc::new(Entry {
                    text: text.into(),
                    schema: Arc::downgrade(&resolved.schema),
                    url: input.url.into(),
                    index,
                    kubernetes: input.is_kubernetes,
                    start_column,
                    directives: doc.directives.clone(),
                    problems: relative_problems(&problems, doc.range.start),
                    replay,
                }),
            );
        }
        problems
    }
}

fn relative_problems(problems: &[Problem], start: TextSize) -> Vec<Problem> {
    problems
        .iter()
        .cloned()
        .map(|mut problem| {
            let range = problem.range;
            problem.range = TextRange::new(range.start() - start, range.end() - start);
            problem
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use oxyaml_schema::{LoadError, SchemaId, SchemaLoader, resolve_schema};
    use oxyaml_syntax::{ColumnUnit, LineIndex, ParseOptions, parse_with};

    use super::*;
    use crate::diagnostics::{
        Diagnostic, FileSchemas, StyleOptions, diagnostics, diagnostics_cached,
    };

    struct InlineSchema(&'static str);

    impl SchemaLoader for InlineSchema {
        fn load(&self, _: &SchemaId) -> Result<String, LoadError> {
            Ok(self.0.to_owned())
        }
    }

    fn run(
        text: &str,
        schema: &ResolvedSchema,
        previous: Option<&ValidationCache>,
    ) -> (Vec<Diagnostic>, ValidationCache) {
        let options = ParseOptions::default();
        let file = parse_with(text, &options, Some(text));
        let index = LineIndex::new(text);
        let doc = Document {
            text,
            line_index: &index,
            unit: ColumnUnit::Utf16,
        };
        let schemas = FileSchemas {
            documents: vec![
                Some(SchemaInput {
                    resolved: Ok(schema),
                    url: "file:///schema.json",
                    uri: "file:///test.yaml",
                    disable_additional_properties: false,
                    include_errors_for_sequence: false,
                    is_kubernetes: false,
                });
                file.documents.len()
            ],
            kubernetes: false,
        };
        let style = StyleOptions::default();
        let cached = diagnostics_cached(doc, &options, &file, &schemas, style, previous);
        assert_eq!(cached.0, diagnostics(doc, &options, &file, &schemas, style));
        cached
    }

    #[test]
    fn unchanged_problems_are_reused_and_moved_after_document_insertion() {
        let schema = resolve_schema(
            &InlineSchema(r#"{"properties":{"a":{"type":"integer"}}}"#),
            &SchemaId::new("file:///schema.json"),
        )
        .unwrap();
        let (_, first) = run("a: 1\n---\na: bad", &schema, None);
        let entry = first
            .entries
            .values()
            .find(|entry| !entry.problems.is_empty())
            .unwrap();
        let (diagnostics, second) = run("a: 12 # é\n---\na: 2\n---\na: bad", &schema, Some(&first));
        assert!(
            second
                .entries
                .values()
                .any(|found| Arc::ptr_eq(found, entry))
        );
        assert_eq!(diagnostics[0].range.start.line, 4);

        let (_, third) = run(
            "a: 12 # é\n---\na: 2\n---\na: bad\n",
            &schema,
            Some(&second),
        );
        assert!(third.entries.iter().all(|(key, found)| {
            second
                .entries
                .get(key)
                .is_none_or(|previous| !Arc::ptr_eq(found, previous))
        }));
    }

    #[test]
    fn many_documents_validated_ahead_match_the_sequential_result() {
        let schema = resolve_schema(
            &InlineSchema(
                r##"{"properties":{"a":{"type":"integer"},
                "b":{"anyOf":[{"type":"string","pattern":"^x"},{"type":"array","items":{"$ref":"#/definitions/n"}}]},
                "c":{"$ref":"#/definitions/n"}},
                "definitions":{"n":{"type":"object","properties":{"k":{"type":"integer","minimum":1}},"required":["k"]}}}"##,
            ),
            &SchemaId::new("file:///schema.json"),
        )
        .unwrap();
        let variants = [
            "a: 1",
            "a: bad",
            "b: xyz",
            "b: [{k: 1}, {k: 0}]",
            "c: {k: 5}",
            "c: {}",
            "a: 1\nb: nope",
        ];
        let text = (0..150)
            .map(|i| variants[(i * i + i / 3) % variants.len()])
            .collect::<Vec<_>>()
            .join("\n---\n");
        let (ahead, _) = run(&text, &schema, None);
        // a previous (empty) revision turns the parallel pass off: every document runs in order
        let (sequential, _) = run(&text, &schema, Some(&ValidationCache::default()));
        assert!(ahead.len() > 50);
        assert_eq!(ahead, sequential);
    }

    #[test]
    fn schema_sequence_uses_the_new_document_index() {
        let schema = resolve_schema(
            &InlineSchema(r#"{"schemaSequence":[{"type":"integer"},{"type":"string"}]}"#),
            &SchemaId::new("file:///schema.json"),
        )
        .unwrap();
        let (diagnostics, first) = run("1\n---\nbad", &schema, None);
        assert_eq!(diagnostics, []);
        let (diagnostics, _) = run("---\nbad", &schema, Some(&first));
        assert_eq!(diagnostics.len(), 1);
    }
}
