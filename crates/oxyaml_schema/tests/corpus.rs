//! Every `SchemaStore` schema loads and resolves, and matches what yls 2.0.0 makes of it
//! (tools/corpus/schema-resolution/expected.json, written by tools/corpus/dump-schema-resolution.mjs); the schemas
//! harvested from yls's own tests resolve without panic.

mod common;

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use common::{MemLoader, OfflineLoader, tools_dir};
use oxyaml_schema::{SchemaId, fingerprint, resolve_schema};
use serde_json::Value;

/// `None` when schema `file` resolves as the oracle did, else why not.
fn compare(loader: &OfflineLoader, file: &str, want: &Value) -> Option<String> {
    let id = SchemaId::new(&format!("https://json.schemastore.org/{file}"));
    let got = resolve_schema(loader, &id);
    let (errors, fp, thrown) = match &got {
        Ok(r) => (
            r.errors
                .iter()
                .map(|e| (e.message.clone(), e.code))
                .collect::<Vec<_>>(),
            Some(fingerprint(&r.schema).to_string()),
            None,
        ),
        Err(e) => (Vec::new(), None, Some(e.to_string())),
    };
    let want_errors: Vec<(String, u32)> = want["errors"].as_array().map_or_else(Vec::new, |a| {
        a.iter()
            .map(|e| {
                (
                    e[0].as_str().unwrap_or_default().to_owned(),
                    u32::try_from(e[1].as_u64().unwrap_or(0)).unwrap_or(0),
                )
            })
            .collect()
    });
    let mut why = Vec::new();
    if want["thrown"].as_str().map(str::to_owned) != thrown {
        why.push(format!("thrown: want {:?} got {thrown:?}", want["thrown"]));
    }
    if thrown.is_none() {
        if errors != want_errors {
            why.push(format!("errors: want {want_errors:?} got {errors:?}"));
        }
        if want["fp"].as_str().map(str::to_owned) != fp {
            why.push(format!("fingerprint: want {} got {fp:?}", want["fp"]));
        }
    }
    (!why.is_empty()).then(|| why.join("; "))
}

#[test]
#[ignore = "corpus-wide (18 s): runs in the CI parity job, cargo test -p oxyaml_schema -- --ignored"]
fn schemastore_schemas_match_the_oracle() {
    let loader = OfflineLoader::new();
    // Ignored by default, so a run asked for it: a missing corpus fails instead of passing silently.
    assert!(
        loader.available(),
        "needs the corpus and the oracle's meta-schemas: cargo xtask corpus, npm ci --prefix tools/oracle"
    );
    let expected: Value = serde_json::from_str(
        &std::fs::read_to_string(tools_dir().join("corpus/schema-resolution/expected.json"))
            .expect("expected.json is committed"),
    )
    .expect("valid json");
    let expected = expected["schemas"].as_object().expect("schemas object");
    let entries: Vec<(&String, &Value)> = expected.iter().collect();
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(String, Option<String>, Duration)>> = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism()
        .map_or(2, usize::from)
        .min(16);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((file, want)) = entries.get(i) else {
                        break;
                    };
                    let t0 = Instant::now();
                    let why = compare(&loader, file, want);
                    results
                        .lock()
                        .unwrap()
                        .push(((*file).clone(), why, t0.elapsed()));
                }
            });
        }
    });
    let results = results.into_inner().unwrap();
    let checked = results.len();
    let mismatches: BTreeMap<String, String> = results
        .iter()
        .filter_map(|(f, w, _)| w.clone().map(|w| (f.clone(), w)))
        .collect();
    let mut times: Vec<_> = results.iter().map(|(f, _, d)| (*d, f.clone())).collect();
    times.sort();
    eprintln!(
        "slowest: {:?}",
        times.iter().rev().take(3).collect::<Vec<_>>()
    );
    assert!(checked > 1000, "only {checked} schemas checked");
    assert!(
        mismatches.is_empty(),
        "{} of {checked} schemas differ from the oracle:\n{}",
        mismatches.len(),
        mismatches
            .iter()
            .take(25)
            .map(|(k, v)| format!("{k}: {v}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn harvested_yls_schemas_resolve_without_panic() {
    let dir = tools_dir().join("corpus/yls-schema-tests");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        eprintln!("skipped: no fixtures");
        return;
    };
    let mut files: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    files.sort();
    let (mut resolved, mut aborted, mut total) = (0, 0, 0);
    for f in files
        .iter()
        .filter(|f| f.extension().is_some_and(|e| e == "json"))
    {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
        let mut loader = MemLoader::default();
        let schemas = v["schemas"].as_array().cloned().unwrap_or_default();
        for s in &schemas {
            for key in ["uri", "doc"] {
                if let Some(u) = s[key].as_str() {
                    loader = loader.with(u, &s["schema"].to_string());
                }
            }
        }
        for s in &schemas {
            let Some(u) = s["uri"].as_str() else { continue };
            total += 1;
            match resolve_schema(&loader, &SchemaId::new(u)) {
                Ok(r) => {
                    let _ = fingerprint(&r.schema);
                    resolved += 1;
                }
                Err(_) => aborted += 1,
            }
        }
    }
    eprintln!(
        "yls fixtures: {total} schemas, {resolved} resolved, {aborted} aborted like yls would"
    );
    assert!(total > 600, "only {total} schemas");
}
