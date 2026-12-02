//! Validator behaviour the harvested yls cases do not exercise: hostile input limits and the draft-04 limits.

mod common;

use common::MemLoader;
use oxyaml_schema::{Problem, SchemaId, ValidationOptions, Validator, resolve_schema};
use oxyaml_syntax::{ParseOptions, parse};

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
