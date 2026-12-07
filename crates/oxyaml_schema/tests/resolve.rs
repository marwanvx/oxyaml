//! Resolution semantics of yls's `resolveSchemaContent` on small hand-written schemas, and robustness on hostile ones.

mod common;

use std::fmt::Write;

use common::MemLoader;
use oxyaml_schema::{ResolveError, ResolvedSchema, Schema, SchemaId, Section, Val, resolve_schema};

const ROOT: &str = "https://example.com/root.json";

fn resolve(root: &str, others: &[(&str, &str)]) -> Result<ResolvedSchema, ResolveError> {
    let mut l = MemLoader::default().with(ROOT, root);
    for (u, t) in others {
        l = l.with(u, t);
    }
    resolve_schema(&l, &SchemaId::new(ROOT))
}

/// The value at a JSON pointer (`/properties/a/type`) of the resolved schema.
fn at(s: &Schema, pointer: &str) -> Option<Val> {
    let mut cur = s.root().clone();
    for part in pointer.split('/').filter(|p| !p.is_empty()) {
        cur = match cur {
            Val::Obj(o) => s.node(o).get(part)?.clone(),
            Val::Arr(a) => s.items(a).get(part.parse::<usize>().ok()?)?.clone(),
            _ => return None,
        };
    }
    Some(cur)
}

#[test]
fn local_ref_is_merged_into_the_referencing_node() {
    let r = resolve(
        r##"{"properties":{"a":{"$ref":"#/definitions/s"}},"definitions":{"s":{"type":"string","minLength":2}}}"##,
        &[],
    )
    .unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(
        at(&r.schema, "/properties/a/type"),
        Some(Val::str_for_test("string"))
    );
    assert!(at(&r.schema, "/properties/a/minLength").is_some());
    assert!(at(&r.schema, "/properties/a/$ref").is_none());
    assert_eq!(
        at(&r.schema, "/properties/a/_$ref"),
        Some(Val::str_for_test("#/definitions/s"))
    );
}

#[test]
fn duplicate_anchors_follow_schema_child_and_js_property_order() {
    let r = resolve(
        r##"{"patternProperties":{"^shadow$":{"$anchor":"shared","type":"object"}},
             "properties":{"10":{"$anchor":"shared","type":"integer"},
                           "01":{"$anchor":"shared","type":"boolean"},
                           "2":{"$anchor":"shared","type":"string"},
                           "value":{"$ref":"#shared"}}}"##,
        &[],
    )
    .unwrap();
    assert_eq!(
        at(&r.schema, "/properties/value/type"),
        Some(Val::str_for_test("string"))
    );
}

#[test]
fn unresolvable_ref_and_failed_load_use_yls_texts() {
    let r = resolve(
        r##"{"properties":{"a":{"$ref":"#/definitions/nope"},"b":{"$ref":"other.json#/definitions/x"}}}"##,
        &[],
    )
    .unwrap();
    let msgs: Vec<_> = r.errors.iter().map(|e| e.message.as_str()).collect();
    assert_eq!(
        msgs,
        [
            "$ref '/definitions/nope' in 'https://example.com/root.json' cannot be resolved.",
            "Problems loading reference 'https://example.com/other.json#/definitions/x': Unable to load schema from 'https://example.com/other.json': no offline copy.",
            "$ref '/definitions/x' in 'https://example.com/other.json' cannot be resolved.",
        ]
    );
    assert!(
        r.errors
            .iter()
            .all(|e| e.code == oxyaml_schema::SCHEMA_RESOLVE_ERROR)
    );
}

#[test]
fn false_ref_target_becomes_not_empty() {
    let r = resolve(
        r##"{"properties":{"a":{"$ref":"#/definitions/no"}},"definitions":{"no":false}}"##,
        &[],
    )
    .unwrap();
    assert!(matches!(
        at(&r.schema, "/properties/a/not"),
        Some(Val::Obj(_))
    ));
}

#[test]
fn ref_siblings_follow_the_draft() {
    // no $schema (and 2019+): { $ref, siblings } becomes allOf [ {$ref merged}, siblings ]
    let r = resolve(r##"{"properties":{"a":{"$ref":"#/definitions/s","maxLength":3}},"definitions":{"s":{"type":"string"}}}"##, &[]).unwrap();
    assert_eq!(
        at(&r.schema, "/properties/a/allOf/0/type"),
        Some(Val::str_for_test("string"))
    );
    assert!(at(&r.schema, "/properties/a/allOf/1/maxLength").is_some());
    assert!(at(&r.schema, "/properties/a/maxLength").is_none());
    // draft-07: the siblings are dropped
    let r = resolve(
        r##"{"$schema":"http://json-schema.org/draft-07/schema#","properties":{"a":{"$ref":"#/definitions/s","maxLength":3}},"definitions":{"s":{"type":"string"}}}"##,
        &[],
    )
    .unwrap();
    assert_eq!(
        at(&r.schema, "/properties/a/type"),
        Some(Val::str_for_test("string"))
    );
    assert!(at(&r.schema, "/properties/a/maxLength").is_none());
    assert!(at(&r.schema, "/_schemaDraft").is_some());
}

#[test]
fn embedded_ids_anchors_and_external_documents() {
    let r = resolve(
        r##"{"$id":"https://example.com/root.json","properties":{
            "a":{"$ref":"item.json"},
            "b":{"$ref":"#known"},
            "c":{"$ref":"https://example.com/embedded"}},
          "definitions":{"k":{"$anchor":"known","type":"integer"},
                         "e":{"$id":"https://example.com/embedded","type":"boolean"}}}"##,
        &[("https://example.com/item.json", r#"{"type":"number"}"#)],
    )
    .unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(
        at(&r.schema, "/properties/a/type"),
        Some(Val::str_for_test("number"))
    );
    assert_eq!(
        at(&r.schema, "/properties/a/url"),
        Some(Val::str_for_test("https://example.com/item.json"))
    );
    assert_eq!(
        at(&r.schema, "/properties/b/type"),
        Some(Val::str_for_test("integer"))
    );
    assert_eq!(
        at(&r.schema, "/properties/c/type"),
        Some(Val::str_for_test("boolean"))
    );
    // the embedded resource attaches at once, the loaded document after the walk
    assert_eq!(
        r.dependencies
            .iter()
            .map(SchemaId::as_str)
            .collect::<Vec<_>>(),
        [
            "https://example.com/embedded",
            "https://example.com/item.json"
        ]
    );
}

#[test]
fn external_schema_loads_stop_at_the_limit() {
    let mut schemas = serde_json::Map::new();
    let mut loader = MemLoader::default();
    for i in 0..65 {
        let name = format!("{i}.json");
        schemas.insert(i.to_string(), serde_json::json!({"$ref": name}));
        loader = loader.with(
            &format!("https://example.com/{name}"),
            r#"{"type":"string"}"#,
        );
    }
    let root = serde_json::json!({"properties": schemas}).to_string();
    let result = resolve_schema(&loader.with(ROOT, &root), &SchemaId::new(ROOT)).unwrap();
    assert_eq!(result.dependencies.len(), 64);
    assert_eq!(result.errors.len(), 1);
    assert!(
        result.errors[0]
            .message
            .starts_with("Problems loading reference '")
    );
    assert!(result.errors[0].message.contains("external load limit"));
}

#[test]
fn transitive_dependencies_are_collected() {
    let r = resolve(
        r#"{"properties":{"a":{"$ref":"https://example.com/mid.json"}}}"#,
        &[
            (
                "https://example.com/mid.json",
                r#"{"$ref":"https://example.com/leaf.json"}"#,
            ),
            ("https://example.com/leaf.json", r#"{"type":"string"}"#),
        ],
    )
    .unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(
        r.dependencies
            .iter()
            .map(SchemaId::as_str)
            .collect::<Vec<_>>(),
        [
            "https://example.com/mid.json",
            "https://example.com/leaf.json"
        ]
    );
}

#[test]
fn yaml_schemas_load_by_extension() {
    let l = MemLoader::default().with("https://example.com/s.yaml", "type: object\nproperties:\n  a: {$ref: '#/definitions/x'}\ndefinitions:\n  x: {type: string}\n");
    let r = resolve_schema(&l, &SchemaId::new("https://example.com/s.yaml")).unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(
        at(&r.schema, "/properties/a/type"),
        Some(Val::str_for_test("string"))
    );
}

#[test]
fn bad_roots_are_reported_not_thrown() {
    let r = resolve("null", &[]).unwrap();
    assert_eq!(
        r.errors[0].message,
        "Schema 'https://example.com/root.json' is not valid: expected a JSON Schema object or boolean, got \"null\"."
    );
    let r = resolve("[1]", &[]).unwrap();
    assert!(r.errors[0].message.ends_with("got \"array\"."));
    let r = resolve("true", &[]).unwrap();
    assert_eq!(r.schema.root_section(), Some(Section::Always));
    let r = resolve("{\"a\": ", &[]).unwrap();
    assert!(r.errors[0].message.starts_with("Unable to parse content from 'https://example.com/root.json': Parse error at line: 1 column: "));
    let r = resolve_schema(&MemLoader::default(), &SchemaId::new(ROOT)).unwrap();
    assert_eq!(
        r.errors[0].message,
        "Unable to load schema from 'https://example.com/root.json': no offline copy."
    );
}

#[test]
fn js_exceptions_abort_like_yls() {
    // a plain-name fragment without an anchor makes yls read `.node` of undefined
    let e = resolve(r##"{"properties":{"a":{"$ref":"#nothing"}}}"##, &[]).unwrap_err();
    assert_eq!(
        e,
        ResolveError::Thrown("Cannot read properties of undefined (reading 'node')".into())
    );
    let e = resolve(r#"{"$ref":"%E0%A4%A"}"#, &[]).unwrap_err();
    assert_eq!(e, ResolveError::Thrown("URI malformed".into()));
}

#[test]
fn get_section_walks_properties_items_and_additional_properties() {
    let r = resolve(
        r#"{"properties":{"a":{"items":{"type":"string"}},"b":{"additionalProperties":{"type":"integer"}}}}"#,
        &[],
    )
    .unwrap();
    let never = |_: &str, _: &str| false;
    let Some(Section::Schema(s)) = r.schema.get_section(&["a", "3"], &never) else {
        panic!("no section")
    };
    assert_eq!(r.schema.node(s).get_str("type"), Some("string"));
    let Some(Section::Schema(s)) = r.schema.get_section(&["b", "anything"], &never) else {
        panic!("no section")
    };
    assert_eq!(r.schema.node(s).get_str("type"), Some("integer"));
    assert!(r.schema.get_section(&["zzz"], &never).is_none());
}

#[test]
fn cycles_and_chains_terminate() {
    // self and mutual references
    let r = resolve(r##"{"definitions":{"a":{"$ref":"#/definitions/b"},"b":{"$ref":"#/definitions/a"}},"$ref":"#"}"##, &[]).unwrap();
    let _ = oxyaml_schema::fingerprint(&r.schema);
    let r = resolve(r##"{"properties":{"self":{"$ref":"#"}}}"##, &[]).unwrap();
    assert_eq!(r.errors, Vec::new());
    // a 20000-long chain of local references
    let mut defs = String::new();
    for i in 0..20_000 {
        write!(defs, r##""d{i}":{{"$ref":"#/definitions/d{}"}},"##, i + 1).unwrap();
    }
    defs.push_str(r#""d20000":{"type":"string"}"#);
    let r = resolve(
        &format!(r##"{{"definitions":{{{defs}}},"$ref":"#/definitions/d0"}}"##),
        &[],
    )
    .unwrap();
    assert_eq!(at(&r.schema, "/type"), Some(Val::str_for_test("string")));
}

#[test]
fn deep_json_and_long_document_chains_do_not_overflow() {
    // deeper than serde_json's limit: reported as a parse error, not a crash
    let deep = format!("{}1{}", "[".repeat(100_000), "]".repeat(100_000));
    let r = resolve(&deep, &[]).unwrap();
    assert!(
        r.errors[0]
            .message
            .starts_with("Unable to parse content from")
    );
    // 300 documents referencing the next one: followed to MAX_EXTERNAL_DEPTH, then reported
    let mut l = MemLoader::default().with(ROOT, r#"{"$ref":"https://example.com/d0.json"}"#);
    for i in 0..300 {
        l = l.with(
            &format!("https://example.com/d{i}.json"),
            &format!(r#"{{"$ref":"https://example.com/d{}.json"}}"#, i + 1),
        );
    }
    let r = resolve_schema(&l, &SchemaId::new(ROOT)).unwrap();
    assert!(
        r.errors
            .iter()
            .any(|e| e.message.contains("schema documents deep")),
        "{:?}",
        r.errors.first()
    );
}

#[test]
fn recursive_anchor_ref_cycle_terminates_without_work_limit() {
    let schema_with_siblings = r#"{
        "$schema": "https://json-schema.org/draft/2019-09/schema",
        "$id": "https://example.com/extended-tree",
        "$recursiveAnchor": true,
        "$ref": "./tree",
        "properties": {"name": {"type": "string"}},
        "$defs": {
            "tree": {
                "$id": "./tree",
                "$recursiveAnchor": true,
                "type": "object",
                "properties": {
                    "node": true,
                    "branches": {
                        "$recursiveAnchor": true,
                        "$ref": "./tree",
                        "unevaluatedProperties": false,
                        "minProperties": 1
                    }
                }
            }
        }
    }"#;
    let t0 = std::time::Instant::now();
    let r = resolve(schema_with_siblings, &[]).expect("cycle must not hit WORK_LIMIT");
    // Generous: an unbounded cycle walk takes far longer.
    assert!(
        t0.elapsed() < std::time::Duration::from_secs(5),
        "took {:?}",
        t0.elapsed()
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);

    let schema_plain = r#"{
        "$schema": "https://json-schema.org/draft/2019-09/schema",
        "$id": "https://example.com/extended",
        "$recursiveAnchor": true,
        "$ref": "./tree",
        "$defs": {
            "tree": {
                "$id": "./tree",
                "$recursiveAnchor": true,
                "type": "object",
                "properties": {
                    "branches": { "$ref": "./tree" }
                }
            }
        }
    }"#;
    let r = resolve(schema_plain, &[]).expect("plain cycle must not hit WORK_LIMIT");
    assert!(r.errors.is_empty(), "{:?}", r.errors);
}

/// Shaped like the Kubernetes `all.json` bundle: a root `oneOf` of external refs into one large
/// definitions document whose types share nested references. The real bundle needs about 3.5M work
/// steps; the limit must leave room for it.
#[test]
fn kubernetes_sized_bundle_resolves_within_the_work_limit() {
    const TYPES: usize = 700;
    let mut defs = String::from(r#"{"definitions":{"Meta":{"type":"object","properties":{"#);
    for p in 0..40 {
        let _ = write!(
            defs,
            r#"{}"m{p}":{{"type":"string","description":"field {p}"}}"#,
            if p == 0 { "" } else { "," }
        );
    }
    defs.push_str(
        r##","owner":{"$ref":"#/definitions/Ref"}}},"Ref":{"type":"object","properties":{"##,
    );
    for p in 0..20 {
        let _ = write!(
            defs,
            r#"{}"r{p}":{{"type":"string"}}"#,
            if p == 0 { "" } else { "," }
        );
    }
    defs.push_str("}}");
    for t in 0..TYPES {
        let _ = write!(
            defs,
            r##","T{t}":{{"type":"object","properties":{{"metadata":{{"$ref":"#/definitions/Meta"}},"spec":{{"type":"object","properties":{{"a":{{"$ref":"#/definitions/Ref"}},"b":{{"type":"integer"}}}}}}}}}}"##
        );
    }
    defs.push_str("}}");
    let mut root = String::from(r#"{"oneOf":["#);
    for t in 0..TYPES {
        let _ = write!(
            root,
            r#"{}{{"$ref":"defs.json#/definitions/T{t}"}}"#,
            if t == 0 { "" } else { "," }
        );
    }
    root.push_str("]}");
    let r = resolve(&root, &[("https://example.com/defs.json", &defs)])
        .expect("a Kubernetes-sized bundle must not hit WORK_LIMIT");
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(
        at(
            &r.schema,
            &format!(
                "/oneOf/{}/properties/metadata/properties/owner/properties/r0/type",
                TYPES - 1
            )
        ),
        Some(Val::str_for_test("string"))
    );
}
