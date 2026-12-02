//! The part of `_metaValidateSchemaNode` (yamlSchemaService.js) that AJV's meta-schema check reports for the harvested yls
//! cases: `type`, `exclusiveMinimum`/`exclusiveMaximum` and `prefixItems`. shortcut: not a general meta-validator (no
//! `minItems`/`uniqueItems` of `type`, no draft-04 `dependencies`), extend when a corpus schema needs it; the message
//! lines are AJV's `${instancePath} : ${message}`.

use std::collections::HashSet;

use crate::arena::{Arena, SchemaRef, Val};

const SIMPLE_TYPES: [&str; 7] = [
    "array", "boolean", "integer", "null", "number", "object", "string",
];
const ENUM: &str = "must be equal to one of the allowed values";

/// The error lines for the schema node `node` of dialect `draft` (4, 7, 19 or 20); a child that has its own `$schema`
/// is left to its own check (yls replaces it with `{}` before validating).
pub(crate) fn errors(a: &Arena, node: SchemaRef, draft: u8) -> Vec<String> {
    let mut out = Vec::new();
    walk(a, node, draft, "", true, &mut HashSet::new(), &mut out);
    out
}

fn pointer_part(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

fn walk(
    a: &Arena,
    node: SchemaRef,
    draft: u8,
    path: &str,
    root: bool,
    seen: &mut HashSet<SchemaRef>,
    out: &mut Vec<String>,
) {
    if !seen.insert(node) || (!root && a.get_truthy(node, "$schema").is_some()) {
        return;
    }
    check_keywords(a, node, draft, path, out);
    let mut child = |value: &Val, at: String| {
        if let Val::Obj(c) = value {
            walk(a, *c, draft, &at, false, seen, out);
        }
    };
    for key in [
        "not",
        "if",
        "then",
        "else",
        "contains",
        "propertyNames",
        "additionalProperties",
        "additionalItems",
        "items",
    ] {
        match a.get(node, key) {
            Some(Val::Arr(items)) if key == "items" => {
                for (i, item) in a.arr(*items).iter().enumerate() {
                    child(item, format!("{path}/items/{i}"));
                }
            }
            Some(value) => child(value, format!("{path}/{key}")),
            None => {}
        }
    }
    let mut maps = vec![
        "properties",
        "patternProperties",
        "definitions",
        "dependencies",
    ];
    if draft >= 19 {
        maps.extend(["$defs", "dependentSchemas"]);
    }
    for key in maps {
        if let Some(Val::Obj(map)) = a.get(node, key) {
            for name in a.js_keys(*map) {
                if let Some(value) = a.get(*map, &name) {
                    child(value, format!("{path}/{key}/{}", pointer_part(&name)));
                }
            }
        }
    }
    for key in ["allOf", "anyOf", "oneOf", "prefixItems"] {
        if let Some(Val::Arr(items)) = a.get(node, key) {
            for (i, item) in a.arr(*items).iter().enumerate() {
                child(item, format!("{path}/{key}/{i}"));
            }
        }
    }
}

fn check_keywords(a: &Arena, node: SchemaRef, draft: u8, path: &str, out: &mut Vec<String>) {
    if let Some(value) = a.get(node, "type") {
        let valid = |v: &Val| v.as_str().is_some_and(|s| SIMPLE_TYPES.contains(&s));
        match value {
            Val::Arr(items) => {
                let bad: Vec<usize> = a
                    .arr(*items)
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| !valid(v))
                    .map(|(i, _)| i)
                    .collect();
                if !bad.is_empty() {
                    out.push(format!("{path}/type : {ENUM}"));
                    out.extend(bad.iter().map(|i| format!("{path}/type/{i} : {ENUM}")));
                    out.push(format!("{path}/type : must match a schema in \"anyOf\""));
                }
            }
            v if valid(v) => {}
            _ => {
                out.push(format!("{path}/type : {ENUM}"));
                out.push(format!("{path}/type : must be array"));
                out.push(format!("{path}/type : must match a schema in \"anyOf\""));
            }
        }
    }
    for key in ["exclusiveMinimum", "exclusiveMaximum"] {
        let Some(value) = a.get(node, key) else {
            continue;
        };
        let (valid, expected) = if draft == 4 {
            (matches!(value, Val::Bool(_)), "boolean")
        } else {
            (matches!(value, Val::Num(_)), "number")
        };
        if !valid {
            out.push(format!("{path}/{key} : must be {expected}"));
        }
    }
    if draft == 20
        && a.get(node, "prefixItems")
            .is_some_and(|v| !matches!(v, Val::Arr(_)))
    {
        out.push(format!("{path}/prefixItems : must be array"));
    }
}
