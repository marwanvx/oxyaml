//! The validation cases harvested from yls's own tests (tools/corpus/yls-schema-tests, expectations recorded from the
//! oracle) produce the oracle's schema diagnostics: range, message, severity, code and source.
//!
//! The harness does what yls does around the validator and nothing more: the association (the modeline or the
//! document URI), `yamlValidation.js`'s merging of adjacent problems and duplicate removal, and the handler's
//! warning-to-error conversion. Fixtures needing anything else are skipped for a stated reason; the pass count is
//! asserted, so a regression or a silent skip fails.

mod common;

use std::collections::BTreeMap;
use std::path::Path;

use common::MemLoader;
use oxyaml_schema::{SchemaId, ValidationOptions, Validator, resolve_schema};
use oxyaml_syntax::{ColumnUnit, LineIndex, ParseOptions, Version};
use serde_json::Value;

/// Fixtures that must pass (the rest are skipped for the reasons printed by the test).
const EXPECTED_PASSED: usize = 116;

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
            d["source"]
                .as_str()
                .unwrap_or("")
                .starts_with("yaml-schema:")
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

/// `yamlValidation.js` (adjacent equal messages merge, duplicates by position and message go) and the handler
/// (warnings become errors, identical diagnostics go).
fn post_process(all: Vec<Diag>, warnings_become_errors: bool) -> Vec<Diag> {
    let mut kept: Vec<Diag> = Vec::new();
    let mut signatures = std::collections::HashSet::new();
    let mut previous: Option<Diag> = None;
    let mut merged_into: Option<usize> = None;
    for d in all {
        if let Some(p) = &previous
            && p.message == d.message
            && p.end.0 == d.start.0
            && p.end.1.abs_diff(d.end.1) >= 1
        {
            if let Some(i) = merged_into {
                kept[i].end = d.end;
            }
            if let Some(p) = previous.as_mut() {
                p.end = d.end;
            }
            continue;
        }
        previous = Some(d.clone());
        let sig = (d.start, d.message.clone());
        if signatures.insert(sig) {
            kept.push(d);
            merged_into = Some(kept.len() - 1);
        } else {
            merged_into = None;
        }
    }
    let mut out: Vec<Diag> = Vec::new();
    for mut d in kept {
        if warnings_become_errors && d.severity == 2 {
            d.severity = 1;
        }
        if !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

#[allow(clippy::too_many_lines)] // one linear pipeline: classify, associate, resolve, validate, compare
fn run(name: &str, j: &Value) -> Outcome {
    let schemas = j["schemas"].as_array().cloned().unwrap_or_default();
    if schemas.is_empty() {
        return Outcome::Skip("no schema registered (association by settings or the network)");
    }
    let all_schemas = serde_json::to_string(&schemas).unwrap_or_default();
    if all_schemas.contains("draft/2019-09") || all_schemas.contains("draft/2020-12") {
        return Outcome::Skip("draft 2019-09 / 2020-12 (part B)");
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
    let resolved = match resolve_schema(&loader, &SchemaId::new(&main)) {
        Ok(r) if r.errors.is_empty() => r,
        _ => {
            return Outcome::Skip(
                "schema load or resolve error (diagnostic outside the validator)",
            );
        }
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
    // yamlDocumentsCache.getYamlDocument(doc, options, true): a blank document is wrapped in `{}` to force the schema
    let wrapped = format!("{{{text}}}");
    let blank = oxyaml_syntax::js_trim(text).is_empty();
    let file = oxyaml_syntax::parse_with(
        if blank { &wrapped } else { text },
        &ParseOptions::from_settings(version, &tags),
        Some(text),
    );
    let options = ValidationOptions {
        is_kubernetes: false,
        disable_additional_properties: settings["disableAdditionalProperties"].as_bool()
            == Some(true)
            || j["disableAdditionalProperties"].as_bool() == Some(true),
    };
    let mut validator = Validator::new(&resolved.schema, options)
        .with_root_url(&main)
        .with_uri(doc_uri);
    let lines = LineIndex::new(text);
    let mut got = Vec::new();
    for doc in &file.documents {
        for p in validator.validate(&doc.ast) {
            if !p.source.starts_with("yaml-schema:") {
                continue;
            }
            let at = |o| {
                let lc = lines.line_col(text, o, ColumnUnit::Utf16);
                (lc.line, lc.col)
            };
            got.push(Diag {
                start: at(p.range.start()),
                end: at(p.range.end()),
                message: p.message,
                severity: u64::from(p.severity.lsp()),
                code: u64::from(p.code),
                source: p.source,
                schema_uri: p.schema_uri,
            });
        }
    }
    // the settingsHandlers cases were recorded through doValidation, not the validation handler that converts
    let got = post_process(got, !name.starts_with("settingsHandlers"));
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
    let shown: Vec<_> = failures.iter().take(60).collect();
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
