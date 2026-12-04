//! Validator behaviour the harvested yls cases do not exercise: hostile input limits and the draft-04 limits.

mod common;

use std::collections::HashMap;
use std::path::Path;

use common::MemLoader;
use oxyaml_schema::{
    LoadError, Problem, SchemaId, SchemaLoader, ValidationOptions, Validator, resolve_schema,
};
use oxyaml_syntax::{ParseOptions, Version, parse};

fn validate_text(schema: &str, text: &str) -> (Vec<Problem>, bool) {
    let loader = MemLoader::default().with("file:///s.json", schema);
    let resolved = resolve_schema(&loader, &SchemaId::new("file:///s.json")).expect("resolves");
    let file = parse(text, &ParseOptions::default());
    let mut v = Validator::new(&resolved.schema, ValidationOptions::default());
    let problems = file
        .documents
        .iter()
        .flat_map(|d| v.validate(&d.ast))
        .collect();
    (problems, v.limit_hit())
}

fn messages(p: &[Problem]) -> Vec<&str> {
    p.iter().map(|p| p.message.as_str()).collect()
}

/// A thread with the stack of a default test thread, so the depth limit has to protect it.
fn small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(f)
        .expect("spawn")
        .join()
        .expect("no panic")
}

#[test]
fn deeply_nested_document_against_a_recursive_schema_stops_at_the_depth_limit() {
    let (problems, limit_hit) = small_stack(|| {
        let schema =
            r##"{"type":"object","properties":{"a":{"$ref":"#"}},"additionalProperties":false}"##;
        let text = "a: ".to_owned() + &"{a: ".repeat(1500) + "{}" + &"}".repeat(1500);
        validate_text(schema, &text)
    });
    assert!(limit_hit);
    assert_eq!(messages(&problems), Vec::<&str>::new());
}

#[test]
fn a_schema_that_refers_to_itself_without_progress_terminates() {
    let (problems, limit_hit) =
        small_stack(|| validate_text(r##"{"allOf":[{"$ref":"#"}]}"##, "a: 1"));
    assert!(limit_hit);
    assert_eq!(messages(&problems), Vec::<&str>::new());
}

#[test]
fn invalid_patterns_are_reported_like_yls_and_never_panic() {
    let (p, _) = validate_text(
        r#"{"properties":{"a":{"pattern":"("},"b":{"pattern":"^[a-z]+$"}},"patternProperties":{"[":{"type":"string"}}}"#,
        "a: x\nb: ABC\nc: 1",
    );
    assert_eq!(
        messages(&p),
        [
            "Invalid pattern: \"(\"",
            "String does not match the pattern of \"^[a-z]+$\"."
        ]
    );
}

#[test]
fn a_non_schema_value_is_a_type_like_in_yls_as_schema() {
    // yls `asSchema("foo")` is `{ type: "foo" }`, which no node matches; a falsy value checks nothing
    let (p, _) = validate_text(r#"{"items":"foo"}"#, "- 1\n- a");
    assert_eq!(
        messages(&p),
        [
            "Incorrect type. Expected \"foo\".",
            "Incorrect type. Expected \"foo\"."
        ]
    );
    let (p, _) = validate_text(r#"{"items":7}"#, "- a");
    assert_eq!(messages(&p), ["Incorrect type. Expected \"7\"."]);
    let (p, _) = validate_text(r#"{"items":""}"#, "- a");
    assert_eq!(messages(&p), Vec::<&str>::new());
}

#[test]
fn draft_04_exclusive_bounds_are_flags_on_minimum_and_maximum() {
    let schema = r#"{"$schema":"http://json-schema.org/draft-04/schema#","properties":{"a":{"minimum":1,"exclusiveMinimum":true},"b":{"maximum":2}}}"#;
    let (p, _) = validate_text(schema, "a: 1\nb: 3");
    assert_eq!(
        messages(&p),
        [
            "Value is below the exclusive minimum of 1.",
            "Value is above the maximum of 2."
        ]
    );
    let draft7 = schema.replace("draft-04", "draft-07").replace("true", "0");
    let (p, _) = validate_text(&draft7, "a: 1\nb: 3");
    assert_eq!(messages(&p), ["Value is above the maximum of 2."]);
}

#[test]
fn one_of_reports_the_best_match_and_multiple_matches() {
    let schema = r#"{"properties":{"a":{"oneOf":[{"type":"string"},{"type":"number"}]},"b":{"oneOf":[{"type":"number"},{"type":"integer"}]}}}"#;
    let (p, _) = validate_text(schema, "a: true\nb: 1");
    assert_eq!(
        messages(&p),
        [
            "Incorrect type. Expected \"string | number\".",
            "Matches multiple schemas when only one must validate."
        ]
    );
}

struct FuzzMemLoader {
    schemas: HashMap<String, String>,
}

impl SchemaLoader for FuzzMemLoader {
    fn load(&self, id: &SchemaId) -> Result<String, LoadError> {
        match self.schemas.get(id.as_str()) {
            Some(text) => Ok(text.clone()),
            None if id.as_str().starts_with("file:") => Ok(String::new()),
            None => Err(LoadError::new("no offline copy")),
        }
    }
}

fn split_nul(bytes: &[u8]) -> (&[u8], &[u8]) {
    match bytes.iter().position(|&b| b == 0) {
        Some(i) => (&bytes[..i], &bytes[i + 1..]),
        None => (bytes, &[]),
    }
}

/// Runs one `fuzz_schema` input byte-for-byte like `fuzz/fuzz_targets/fuzz_schema.rs`.
fn run_fuzz_schema_input(data: &[u8]) -> Option<(Vec<Problem>, bool)> {
    let (&selector, rest) = data.split_first()?;
    let has_other = selector & 8 != 0;
    let (schema_bytes, tail) = split_nul(rest);
    let (doc_bytes, other_bytes) = if has_other {
        let (doc, other) = split_nul(tail);
        (doc, Some(other))
    } else {
        (tail, None)
    };
    let root_id = SchemaId::new("file:///fuzz/root.json");
    let mut schemas = HashMap::with_capacity(if has_other { 2 } else { 1 });
    schemas.insert(
        root_id.as_str().to_owned(),
        String::from_utf8_lossy(schema_bytes).into_owned(),
    );
    if let Some(other) = other_bytes {
        let other_id = SchemaId::new("file:///fuzz/other.json");
        schemas.insert(
            other_id.as_str().to_owned(),
            String::from_utf8_lossy(other).into_owned(),
        );
    }
    let loader = FuzzMemLoader { schemas };
    let resolved = resolve_schema(&loader, &root_id).ok()?;
    let version = if selector & 4 == 0 {
        Version::V1_2
    } else {
        Version::V1_1
    };
    let parse_options = ParseOptions::from_settings::<&str>(version, &[]);
    let parsed = parse(&String::from_utf8_lossy(doc_bytes), &parse_options);
    let options = ValidationOptions {
        is_kubernetes: selector & 1 != 0,
        disable_additional_properties: selector & 2 != 0,
    };
    let mut validator = Validator::new(&resolved.schema, options);
    let mut problems = Vec::new();
    for doc in &parsed.documents {
        problems.extend(validator.validate(&doc.ast));
    }
    Some((problems, validator.limit_hit()))
}

#[test]
fn fuzz_schema_regression_inputs_finish_promptly() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/regressions/fuzz_schema");
    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .expect("fuzz/regressions/fuzz_schema exists")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    entries.sort();
    assert!(
        entries.len() >= 3,
        "expected the committed fuzz_schema regression inputs in {}",
        dir.display()
    );
    for path in entries {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        let data = std::fs::read(&path).expect("read regression input");
        let (problems, limit_hit) = small_stack(move || {
            run_fuzz_schema_input(&data).unwrap_or_else(|| (Vec::new(), false))
        });
        match name.as_str() {
            "anyof_exponential" => {
                assert!(problems.is_empty(), "anyof_exponential should pass");
                assert!(
                    !limit_hit,
                    "anyof_exponential should finish via memoization"
                );
            }
            "anyof_exponential_array" => {
                assert!(
                    !problems.is_empty(),
                    "anyof_exponential_array should keep problems found before the step limit"
                );
                assert!(
                    limit_hit,
                    "anyof_exponential_array should stop at MAX_STEPS"
                );
            }
            "dynamic_ref_loop" => {
                assert!(limit_hit, "dynamic_ref_loop should cut the recursion cycle");
            }
            "recursive_anchor_ref_loop" => {
                assert!(
                    !limit_hit,
                    "recursive_anchor_ref_loop should finish without hitting validator limit"
                );
            }
            _ => {}
        }
    }
}

#[test]
fn all_of_problem_doubling_stops_at_the_step_limit() {
    let mut defs = Vec::new();
    for i in 0..30 {
        defs.push(format!(
            r##""l{i}":{{"allOf":[{{"$ref":"#/definitions/l{n}"}},{{"$ref":"#/definitions/l{n}"}}]}}"##,
            n = i + 1
        ));
    }
    defs.push(r#""l30":{"type":"string","enum":["a"]}"#.to_owned());
    let schema = format!(
        r##"{{"definitions":{{{}}},"$ref":"#/definitions/l0"}}"##,
        defs.join(",")
    );
    let (_, limit_hit) = small_stack(move || validate_text(&schema, "1\n"));
    assert!(limit_hit);
}

const LARGE_ARRAY_SCHEMA: &str = r#"{"type":"array","items":{"type":"object","properties":{"a":{"type":"number"},"b":{"anyOf":[{"type":"string"},{"type":"integer"}]},"c":{"enum":["x","y"]}},"required":["a"]}}"#;

fn generate_large_array(items: usize) -> String {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(items * 26 + 64);
    text.push_str("# yaml-language-server: $schema=./s.json\n");
    for i in 0..items {
        let _ = writeln!(text, "- a: {i}\n  b: s{i}\n  c: x");
    }
    text.push_str("- a: oops\n  c: z\n");
    text
}

fn assert_large_array_errors(items: usize) -> std::time::Duration {
    let loader = MemLoader::default().with("file:///s.json", LARGE_ARRAY_SCHEMA);
    let resolved = resolve_schema(&loader, &SchemaId::new("file:///s.json")).expect("resolves");
    let text = generate_large_array(items);
    let file = parse(&text, &ParseOptions::default());
    let t0 = std::time::Instant::now();
    let mut validator = Validator::new(&resolved.schema, ValidationOptions::default());
    let problems: Vec<Problem> = file
        .documents
        .iter()
        .flat_map(|d| validator.validate(&d.ast))
        .collect();
    let elapsed = t0.elapsed();
    assert!(
        !validator.limit_hit(),
        "legitimate {items}-item file must not hit the step limit"
    );
    assert_eq!(
        messages(&problems),
        [
            "Incorrect type. Expected \"number\".",
            "Value is not accepted. Valid values: \"x\", \"y\"."
        ]
    );
    let lines: Vec<usize> = problems
        .iter()
        .map(|p| text[..usize::from(p.range.start())].matches('\n').count())
        .collect();
    assert_eq!(lines, [items * 3 + 1, items * 3 + 2]);
    elapsed
}

#[test]
fn large_array_20k_items_reports_trailing_errors() {
    let _ = assert_large_array_errors(20_000);
}

#[test]
fn large_array_200k_items_reports_trailing_errors() {
    let elapsed = assert_large_array_errors(200_000);
    // Generous (10x the expected time): catches quadratic validation, not a slow machine.
    if !cfg!(debug_assertions) {
        assert!(
            elapsed < std::time::Duration::from_secs(20),
            "200k-item validation took {elapsed:?}"
        );
    }
}

#[test]
fn matching_schemas_tracks_not_combinators_and_autocomplete() {
    let schema = r#"{
        "type": "object",
        "properties": {
            "mode": {
                "if": { "const": "a" },
                "then": { "enum": ["alpha", "beta"] },
                "else": { "enum": ["gamma"] }
            },
            "blocked": { "not": { "type": "string", "title": "NotString" } },
            "double_not": { "not": { "not": { "type": "number", "title": "DoubleNot" } } }
        }
    }"#;
    let loader = MemLoader::default().with("file:///s.json", schema);
    let resolved = resolve_schema(&loader, &SchemaId::new("file:///s.json")).expect("resolves");
    let file = parse(
        "mode: a\nblocked: 1\ndouble_not: 2",
        &ParseOptions::default(),
    );
    let ast = &file.documents[0].ast;

    let mut v = Validator::new(&resolved.schema, ValidationOptions::default());
    let matches_normal = v.matching_schemas(ast, None, None, false);
    // `not` inverts `NotString`; double `not` flips `DoubleNot` back to non-inverted.
    let not_str = matches_normal
        .iter()
        .find(|m| {
            m.schema
                .and_then(|r| resolved.schema.node(r).get_str("title"))
                == Some("NotString")
        })
        .expect("NotString match");
    assert!(not_str.inverted);
    let double_not = matches_normal
        .iter()
        .find(|m| {
            m.schema
                .and_then(|r| resolved.schema.node(r).get_str("title"))
                == Some("DoubleNot")
        })
        .expect("DoubleNot match");
    assert!(!double_not.inverted);

    // Without callFromAutoComplete, `if` branch's schema (`const: "a"`) is merged; with it, `if` is not merged.
    let has_const_a = |matches: &[oxyaml_schema::SchemaMatch]| {
        matches.iter().any(|m| {
            m.schema
                .and_then(|r| resolved.schema.node(r).get("const"))
                .is_some()
        })
    };
    assert!(has_const_a(&matches_normal));
    let mut v_ac = Validator::new(&resolved.schema, ValidationOptions::default());
    let matches_ac = v_ac.matching_schemas(ast, None, None, true);
    assert!(!has_const_a(&matches_ac));

    let has_enum = |matches: &[oxyaml_schema::SchemaMatch], target: &str| {
        matches.iter().any(|m| {
            m.schema
                .and_then(|r| resolved.schema.node(r).get("enum"))
                .is_some_and(|e| {
                    matches!(e, oxyaml_schema::Val::Arr(a) if resolved.schema.items(*a).iter().any(|v| v.as_str() == Some(target)))
                })
        })
    };

    // `callFromAutoComplete` treats empty/prefix value as matching enum/const in `if`.
    let partial_file = parse("mode: al\n", &ParseOptions::default());
    let mut v_partial = Validator::new(&resolved.schema, ValidationOptions::default());
    let m_partial_ac = v_partial.matching_schemas(&partial_file.documents[0].ast, None, None, true);
    assert!(has_enum(&m_partial_ac, "gamma"));

    // Empty property (`mode: `) matches `const: "a"` in `if` when `callFromAutoComplete` is true.
    let empty_val = parse("mode: \n", &ParseOptions::default());
    let mut v_empty = Validator::new(&resolved.schema, ValidationOptions::default());
    let m_empty_ac = v_empty.matching_schemas(&empty_val.documents[0].ast, None, None, true);
    assert!(has_enum(&m_empty_ac, "alpha"));
}

#[test]
fn matching_schemas_skips_contains_and_property_names() {
    let schema = r#"{
        "type": "object",
        "propertyNames": { "title": "PropNameOnly", "type": "string" },
        "properties": {
            "list": {
                "type": "array",
                "contains": { "title": "ContainsOnly", "type": "number" }
            }
        }
    }"#;
    let loader = MemLoader::default().with("file:///s.json", schema);
    let resolved = resolve_schema(&loader, &SchemaId::new("file:///s.json")).expect("resolves");
    let file = parse("list:\n  - 1\n", &ParseOptions::default());
    let mut v = Validator::new(&resolved.schema, ValidationOptions::default());
    let matches = v.matching_schemas(&file.documents[0].ast, None, None, false);
    for forbidden in ["PropNameOnly", "ContainsOnly"] {
        assert!(
            !matches.iter().any(|m| {
                m.schema
                    .and_then(|r| resolved.schema.node(r).get_str("title"))
                    == Some(forbidden)
            }),
            "NoOpSchemaCollector must skip {forbidden}"
        );
    }
}
