//! The validation cases harvested from yls's own tests (tools/corpus/yls-schema-tests, expectations recorded from the
//! oracle) produce the oracle's schema diagnostics: range, message, severity, code and source.
//!
//! The association is `oxyaml_resolver`'s (the fixture's `languageService.configure` schema list, modelines, `$schema`,
//! priorities, Kubernetes paths); the rest is `oxyaml_ide`'s diagnostics (`yamlValidation.js`'s merging of adjacent
//! problems and duplicate removal, the handler's warning-to-error conversion). A fixture whose schema yls fetched
//! over the network is skipped; the pass count is asserted, so a regression or a silent skip fails.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use oxyaml_ide::diagnostics::{
    Document, FileSchemas, FlowStyle, SchemaInput, StyleOptions, diagnostics, do_validation,
};
use oxyaml_resolver::{
    Associations, CustomSchemaProvider, Priority, Registration, Resolved, SchemaService, SchemaUri,
    is_kubernetes, schema_from_modeline,
};
use oxyaml_schema::{LoadError, SchemaId, SchemaLoader};
use oxyaml_syntax::{ColumnUnit, LineIndex, ParseOptions, Version};
use serde_json::Value;

/// Schemas by normalized id, as the fixture registered them.
struct MemLoader {
    schemas: HashMap<String, String>,
    /// A schema that is neither registered nor a file was asked for: yls fetched it over the network.
    network: AtomicBool,
}

impl MemLoader {
    fn with(mut self, url: &str, text: &str) -> Self {
        self.schemas
            .insert(SchemaId::new(url).to_string(), text.to_owned());
        self
    }
}

impl SchemaLoader for MemLoader {
    fn load(&self, id: &SchemaId) -> Result<String, LoadError> {
        match self.schemas.get(id.as_str()) {
            Some(text) => Ok(text.clone()),
            // the real loader reads a missing file as '' ("No content")
            None if id.as_str().starts_with("file:") => Ok(String::new()),
            None => {
                self.network.store(true, Ordering::Relaxed);
                Err(LoadError::new("no offline copy"))
            }
        }
    }
}

struct FixtureProvider {
    schemas: Vec<String>,
}

impl CustomSchemaProvider for FixtureProvider {
    fn registered(&self) -> bool {
        true
    }

    fn schemas(&self, resource: &str) -> Result<Vec<String>, String> {
        Ok(self
            .schemas
            .iter()
            .filter(|uri| **uri == resource || **uri == format!("file:///{resource}"))
            .cloned()
            .collect())
    }
}

/// Fixtures that must pass (the rest are skipped for the reasons printed by the test).
const EXPECTED_PASSED: usize = 710;

#[derive(Clone, PartialEq, Debug)]
struct Diag {
    start: (u32, u32),
    end: (u32, u32),
    message: String,
    severity: u64,
    code: u64,
    source: String,
    schema_uri: Vec<String>,
}

enum Outcome {
    Pass,
    Skip(&'static str),
    Fail(String),
}

/// `languageService.configure`'s schema list as the fixture recorded it.
fn registrations(settings: &Value) -> Vec<Registration> {
    settings["schemas"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let file_match = match &entry["fileMatch"] {
                Value::String(glob) => vec![glob.clone()],
                other => other
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|g| g.as_str().map(str::to_owned))
                    .collect(),
            };
            Some(Registration {
                uri: SchemaUri::new(entry["uri"].as_str()?),
                file_match,
                priority: Priority(
                    entry["priority"]
                        .as_u64()
                        .and_then(|p| u8::try_from(p).ok())
                        .unwrap_or(0),
                ),
            })
        })
        .collect()
}

/// Validator problems (`yaml-schema: ...` sources) and the schema's own problems (`addSchemaProblem`: source YAML, code
/// `ErrorCode.SchemaResolveError` and up).
fn is_schema_diag(source: &str, code: u64) -> bool {
    source.starts_with("yaml-schema:") || code >= 0x10000
}

fn has_schema_sequence(j: &Value) -> bool {
    let contains = |schemas: &Value| {
        schemas
            .as_array()
            .into_iter()
            .flatten()
            .any(|schema| schema["schema"]["schemaSequence"].is_array())
    };
    contains(&j["schemas"]) || contains(&j["settings"]["schemas"])
}

fn expected_diags(j: &Value, compare_all: bool) -> Vec<Diag> {
    let pos = |v: &Value| {
        (
            u32::try_from(v["line"].as_u64().unwrap_or(0)).unwrap_or(0),
            u32::try_from(v["character"].as_u64().unwrap_or(0)).unwrap_or(0),
        )
    };
    j["expected"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| {
            compare_all
                || is_schema_diag(
                    d["source"].as_str().unwrap_or(""),
                    d["code"].as_u64().unwrap_or(0),
                )
        })
        .map(|d| Diag {
            start: pos(&d["range"]["start"]),
            end: pos(&d["range"]["end"]),
            message: d["message"].as_str().unwrap_or("").to_owned(),
            severity: d["severity"].as_u64().unwrap_or(0),
            code: d["code"].as_u64().unwrap_or(0),
            source: d["source"].as_str().unwrap_or("").to_owned(),
            schema_uri: d["data"]["schemaUri"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect(),
        })
        .collect()
}

#[allow(clippy::too_many_lines)] // one linear pipeline: classify, associate, resolve, validate, compare
fn run(name: &str, j: &Value) -> Outcome {
    if j["text"].is_null() {
        return Outcome::Skip(
            "fixture text is null (the yls test passed no content: nothing to validate)",
        );
    }
    let settings = &j["settings"];
    let compare_all = has_schema_sequence(j);
    let text = j["text"].as_str().unwrap_or("");
    let doc_uri = j["uri"].as_str().unwrap_or("");
    let registered: Vec<String> = j["schemas"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s["uri"].as_str().map(str::to_owned))
        .collect();
    let mut loader = MemLoader {
        schemas: HashMap::new(),
        network: AtomicBool::new(false),
    };
    // the provider's schemas, then the ones `configure` was given inline
    let inline = settings["schemas"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| !s["schema"].is_null());
    for s in j["schemas"].as_array().into_iter().flatten().chain(inline) {
        if let (Some(uri), Ok(body)) = (s["uri"].as_str(), serde_json::to_string(&s["schema"])) {
            loader = loader.with(uri, &body);
        }
    }
    let service =
        SchemaService::new(loader).with_custom_schema_provider(Arc::new(FixtureProvider {
            schemas: registered,
        }));
    let associations = Associations::new(registrations(settings));
    let tags: Vec<String> = settings["customTags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| t.as_str().map(str::to_owned))
        .collect();
    let version = if settings["yamlVersion"].as_str() == Some("1.1") {
        Version::V1_1
    } else {
        Version::V1_2
    };
    let options = ParseOptions::from_settings(version, &tags);
    let file = oxyaml_syntax::parse_with(text, &options, Some(text));
    let lines = LineIndex::new(text);
    let document = Document {
        text,
        line_index: &lines,
        unit: ColumnUnit::Utf16,
    };
    // the yls tests set `specificValidatorPaths` themselves, so the fixture's value is the truth, not the derivation
    // from the schema list (tests/association.rs of oxyaml_resolver covers that)
    let kubernetes = Associations::new([Registration {
        uri: SchemaUri::new("kubernetes"),
        file_match: j["specificValidatorPaths"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p.as_str().map(str::to_owned))
            .collect(),
        priority: Priority::NONE,
    }])
    .is_kubernetes_document(doc_uri);
    let resolved: Vec<Option<(Resolved, bool)>> = file
        .documents
        .iter()
        .map(|yaml_document| {
            let association = service.associate(&associations, doc_uri, yaml_document, None)?;
            let modeline_kubernetes =
                schema_from_modeline(&yaml_document.header_comments).is_some_and(is_kubernetes);
            Some((
                service.resolve(&association, doc_uri),
                kubernetes || modeline_kubernetes,
            ))
        })
        .collect();
    if resolved.iter().all(Option::is_none) {
        return Outcome::Skip("no schema applies to the document (the yls test registered none)");
    }
    let disable_additional_properties = settings["disableAdditionalProperties"].as_bool()
        == Some(true)
        || j["disableAdditionalProperties"].as_bool() == Some(true);
    let inputs = FileSchemas {
        documents: resolved
            .iter()
            .map(|found| {
                found.as_ref().map(|(resolved, is_kubernetes)| SchemaInput {
                    resolved: (*resolved.outcome).as_ref(),
                    url: resolved.uri.as_str(),
                    uri: doc_uri,
                    disable_additional_properties,
                    is_kubernetes: *is_kubernetes,
                    include_errors_for_sequence: resolved.include_errors_for_sequence,
                })
            })
            .collect(),
        kubernetes,
    };
    let style = StyleOptions {
        flow_mapping: if settings["flowMapping"].as_str() == Some("forbid") {
            FlowStyle::Forbid
        } else {
            FlowStyle::Allow
        },
        flow_sequence: if settings["flowSequence"].as_str() == Some("forbid") {
            FlowStyle::Forbid
        } else {
            FlowStyle::Allow
        },
        key_ordering: settings["keyOrdering"].as_bool() == Some(true),
    };
    // the settingsHandlers cases were recorded through doValidation, not the validation handler that converts
    let all = if name.starts_with("settingsHandlers") {
        do_validation(document, &options, &file, &inputs, style)
    } else {
        diagnostics(document, &options, &file, &inputs, style)
    };
    let got: Vec<Diag> = all
        .into_iter()
        .filter(|d| {
            compare_all || is_schema_diag(&d.source, u64::from(d.code.as_u32().unwrap_or(0)))
        })
        .map(|d| Diag {
            start: (d.range.start.line, d.range.start.col),
            end: (d.range.end.line, d.range.end.col),
            severity: d.severity as u64,
            code: u64::from(d.code.as_u32().unwrap_or(0)),
            schema_uri: d.data.as_ref().map_or_else(Vec::new, |data| {
                data["schemaUri"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.as_str().map(str::to_owned))
                    .collect()
            }),
            message: d.message,
            source: d.source.into_owned(),
        })
        .collect();
    if service.loader().network.load(Ordering::Relaxed) {
        return Outcome::Skip(
            "schema content only available over the network (Kubernetes all.json)",
        );
    }
    let want = expected_diags(j, compare_all);
    if got == want {
        Outcome::Pass
    } else {
        let short = |v: &[Diag]| {
            v.iter()
                .map(|d| {
                    format!(
                        "{:?}-{:?} {} [{}] code {} {:?}",
                        d.start, d.end, d.message, d.source, d.code, d.schema_uri
                    )
                })
                .collect::<Vec<_>>()
        };
        Outcome::Fail(format!(
            "want {:?}\n   got  {:?}",
            short(&want),
            short(&got)
        ))
    }
}

#[test]
fn harvested_yls_cases_match_the_oracle() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/corpus/yls-schema-tests");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("tools/corpus/yls-schema-tests is committed")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    assert!(files.len() > 700, "fixtures missing: {}", files.len());
    let (mut passed, mut failures) = (0usize, Vec::new());
    let mut skipped: BTreeMap<&str, usize> = BTreeMap::new();
    for f in &files {
        let j: Value =
            serde_json::from_str(&std::fs::read_to_string(f).expect("read")).expect("json");
        match run(f.file_name().and_then(|n| n.to_str()).unwrap_or(""), &j) {
            Outcome::Pass => passed += 1,
            Outcome::Skip(why) => *skipped.entry(why).or_default() += 1,
            Outcome::Fail(why) => failures.push(format!(
                "{} ({})\n{why}",
                f.file_name().and_then(|n| n.to_str()).unwrap_or("?"),
                j["name"].as_str().unwrap_or("")
            )),
        }
    }
    println!(
        "passed {passed}, failed {}, skipped {skipped:#?}",
        failures.len()
    );
    let shown: Vec<_> = failures.iter().take(10).collect();
    assert!(
        failures.is_empty(),
        "{} failures, first: {shown:#?}",
        failures.len()
    );
    assert_eq!(
        passed, EXPECTED_PASSED,
        "pass count changed (skips: {skipped:?})"
    );
}
