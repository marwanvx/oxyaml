//! The validation cases harvested from yls's own tests (tools/corpus/yls-schema-tests, expectations recorded from the
//! oracle) produce the oracle's schema diagnostics: range, message, severity, code and source.
//!
//! The harness does the association (the modeline or the document URI) and hands the rest to `oxyaml_ide`'s diagnostics
//! (`yamlValidation.js`'s merging of adjacent problems and duplicate removal, the handler's warning-to-error conversion). Fixtures needing anything else are skipped for a stated reason; the pass count is
//! asserted, so a regression or a silent skip fails.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use oxyaml_ide::diagnostics::{Document, SchemaInput, diagnostics, do_validation};
use oxyaml_schema::{LoadError, SchemaId, SchemaLoader, resolve_schema};
use oxyaml_syntax::{ColumnUnit, LineIndex, ParseOptions, Version};
use serde_json::Value;

/// Schemas by normalized id, as the fixture registered them.
#[derive(Default)]
struct MemLoader(HashMap<String, String>);

impl MemLoader {
    fn with(mut self, url: &str, text: &str) -> Self {
        self.0
            .insert(SchemaId::new(url).to_string(), text.to_owned());
        self
    }
}

impl SchemaLoader for MemLoader {
    fn load(&self, id: &SchemaId) -> Result<String, LoadError> {
        match self.0.get(id.as_str()) {
            Some(text) => Ok(text.clone()),
            // the real loader reads a missing file as '' ("No content")
            None if id.as_str().starts_with("file:") => Ok(String::new()),
            None => Err(LoadError::new("no offline copy")),
        }
    }
}

/// Fixtures that must pass (the rest are skipped for the reasons printed by the test).
const EXPECTED_PASSED: usize = 695;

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

fn modeline_schema(text: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let rest = l.trim_start().strip_prefix('#')?.trim_start();
        let rest = rest.strip_prefix("yaml-language-server")?.trim_start();
        let rest = rest.strip_prefix(':')?.trim_start();
        let rest = rest.strip_prefix("$schema=")?;
        rest.split_whitespace().next().map(str::to_owned)
    })
}

/// Validator problems (`yaml-schema: ...` sources) and the schema's own problems (`addSchemaProblem`: source YAML, code
/// `ErrorCode.SchemaResolveError` and up).
fn is_schema_diag(source: &str, code: u64) -> bool {
    source.starts_with("yaml-schema:") || code >= 0x10000
}

fn expected_diags(j: &Value) -> Vec<Diag> {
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
            is_schema_diag(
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
    let schemas = j["schemas"].as_array().cloned().unwrap_or_default();
    if schemas.is_empty() {
        return Outcome::Skip("no schema registered (association by settings or the network)");
    }
    if j["text"].is_null() {
        return Outcome::Skip(
            "fixture text is null (the yls test passed no content: nothing to validate)",
        );
    }
    let settings = &j["settings"];
    if settings["isKubernetes"].as_bool() == Some(true)
        || j["specificValidatorPaths"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
    {
        return Outcome::Skip("Kubernetes association");
    }
    let text = j["text"].as_str().unwrap_or("");
    let doc_uri = j["uri"].as_str().unwrap_or("");
    let main = modeline_schema(text).or_else(|| {
        schemas
            .iter()
            .filter_map(|s| s["uri"].as_str())
            .find(|u| *u == doc_uri || *u == format!("file:///{doc_uri}"))
            .map(str::to_owned)
    });
    let Some(main) = main else {
        return Outcome::Skip(
            "association the harness does not resolve (settings, disableSchemaDetection)",
        );
    };
    let mut loader = MemLoader::default();
    for s in &schemas {
        if let (Some(uri), Ok(body)) = (s["uri"].as_str(), serde_json::to_string(&s["schema"])) {
            loader = loader.with(uri, &body);
        }
    }
    let Ok(resolved) = resolve_schema(&loader, &SchemaId::new(&main)) else {
        return Outcome::Skip("resolution threw (no diagnostic in yls either)");
    };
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
    let file = oxyaml_syntax::parse_with(
        text,
        &ParseOptions::from_settings(version, &tags),
        Some(text),
    );
    let lines = LineIndex::new(text);
    let document = Document {
        text,
        line_index: &lines,
        unit: ColumnUnit::Utf16,
    };
    let input = SchemaInput {
        resolved: Ok(&resolved),
        url: &main,
        uri: doc_uri,
        disable_additional_properties: settings["disableAdditionalProperties"].as_bool()
            == Some(true)
            || j["disableAdditionalProperties"].as_bool() == Some(true),
    };
    let options = ParseOptions::from_settings(version, &tags);
    // the settingsHandlers cases were recorded through doValidation, not the validation handler that converts
    let all = if name.starts_with("settingsHandlers") {
        do_validation(document, &options, &file, Some(&input))
    } else {
        diagnostics(document, &options, &file, Some(&input))
    };
    let got: Vec<Diag> = all
        .into_iter()
        .filter(|d| is_schema_diag(&d.source, u64::from(d.code)))
        .map(|d| Diag {
            start: (d.range.start.line, d.range.start.col),
            end: (d.range.end.line, d.range.end.col),
            severity: d.severity as u64,
            code: u64::from(d.code),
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
    let want = expected_diags(j);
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
