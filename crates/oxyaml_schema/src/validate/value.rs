//! JS value semantics the validator needs: `getNodeValue`, `equals`, `JSON.stringify`, `floatSafeRemainder`.

use std::collections::HashSet;

use indexmap::IndexMap;
use oxyaml_syntax::{Ast, AstId, AstKind, JsString, number_to_string};

use crate::{Arena, Val};

const MAX_VALUE_DEPTH: usize = 256;

/// A value as `getNodeValue(node)` returns it.
#[derive(Debug)]
pub(crate) enum JVal {
    Undefined,
    Null,
    Bool(bool),
    Num(f64),
    Str(JsString),
    Arr(Vec<JVal>),
    Obj(IndexMap<String, JVal>),
}

/// `String(keyNode.value)` (`undefined` for a collection key).
pub(crate) fn key_string(ast: &Ast, key: Option<AstId>) -> String {
    key.and_then(|k| ast.node(k).kind.js_value())
        .map_or_else(|| "undefined".to_owned(), |v| v.to_js_string())
}

/// `getNodeValue` (`utils/astNodeUtils.js`); nesting beyond [`MAX_VALUE_DEPTH`] reads as `undefined`.
pub(crate) fn node_value(ast: &Ast, id: AstId, depth: usize) -> JVal {
    if depth > MAX_VALUE_DEPTH {
        return JVal::Undefined;
    }
    match &ast.node(id).kind {
        AstKind::Array { items } => JVal::Arr(
            items
                .iter()
                .map(|i| node_value(ast, *i, depth + 1))
                .collect(),
        ),
        AstKind::Object { properties } => {
            let mut out = IndexMap::new();
            for p in properties {
                if let AstKind::Property {
                    key,
                    value: Some(v),
                } = &ast.node(*p).kind
                {
                    out.insert(key_string(ast, *key), node_value(ast, *v, depth + 1));
                }
            }
            JVal::Obj(out)
        }
        AstKind::Null => JVal::Null,
        AstKind::String(s) => JVal::Str(s.clone()),
        AstKind::Number { value, .. } => JVal::Num(*value),
        AstKind::Boolean { value, .. } => JVal::Bool(*value),
        AstKind::Property { .. } => JVal::Undefined,
    }
}

fn utf16_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// `equals(one, other)` (`utils/objects.js`) with the schema side an arena value.
pub(crate) fn equals(one: &JVal, other: &Val, arena: &Arena, depth: usize) -> bool {
    if depth > MAX_VALUE_DEPTH {
        return false;
    }
    match (one, other) {
        (JVal::Null, Val::Null) => true,
        (JVal::Bool(a), Val::Bool(b)) => a == b,
        (JVal::Num(a), Val::Num(b)) => b.as_f64() == Some(*a),
        (JVal::Str(JsString::Valid(a)), Val::Str(b)) => a.as_str() == &**b,
        (JVal::Arr(a), Val::Arr(b)) => {
            let b = arena.arr(*b);
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| equals(x, y, arena, depth + 1))
        }
        (JVal::Obj(a), Val::Obj(b)) => {
            let map = arena.obj(*b);
            if a.len() != map.len() {
                return false;
            }
            let mut ours: Vec<&String> = a.keys().collect();
            let mut theirs: Vec<&str> = map.keys().map(|k| &**k).collect();
            ours.sort_by(|x, y| utf16_cmp(x, y));
            theirs.sort_by(|x, y| utf16_cmp(x, y));
            ours.iter().zip(&theirs).all(|(x, y)| x.as_str() == *y)
                && a.iter().all(|(k, v)| {
                    map.get(k.as_str())
                        .is_some_and(|o| equals(v, o, arena, depth + 1))
                })
        }
        _ => false,
    }
}

/// A key for JS `===` on primitives (`None`: never equal to anything, like NaN, an array or an object).
pub(crate) fn strict_key(v: &JVal) -> Option<(u8, String)> {
    match v {
        JVal::Null => Some((0, String::new())),
        JVal::Bool(b) => Some((1, b.to_string())),
        JVal::Num(n) if !n.is_nan() => Some((2, number_to_string(*n))),
        JVal::Str(JsString::Valid(s)) => Some((3, s.clone())),
        JVal::Str(JsString::Lone(u)) => Some((4, format!("{u:?}"))),
        _ => None,
    }
}

/// `values.some((v, i) => i !== values.lastIndexOf(v))`.
pub(crate) fn has_duplicates(values: &[JVal]) -> bool {
    let mut seen = HashSet::new();
    values
        .iter()
        .filter_map(strict_key)
        .any(|k| !seen.insert(k))
}

/// `JSON.stringify(value)` of an arena value (nesting beyond 64 levels reads as `null`).
pub(crate) fn json_stringify_val(arena: &Arena, v: &Val) -> String {
    let mut out = String::new();
    stringify(arena, v, 0, &mut out);
    out
}

fn stringify(arena: &Arena, v: &Val, depth: usize, out: &mut String) {
    if depth > 64 {
        out.push_str("null");
        return;
    }
    match v {
        Val::Null => out.push_str("null"),
        Val::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Val::Num(n) => {
            out.push_str(&number_to_string(n.as_f64().unwrap_or(f64::NAN)).replace("NaN", "null"));
        }
        Val::Str(s) => out.push_str(&oxyaml_syntax::json_stringify(s)),
        Val::Arr(a) => {
            out.push('[');
            for (i, x) in arena.arr(*a).iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                stringify(arena, x, depth + 1, out);
            }
            out.push(']');
        }
        Val::Obj(o) => {
            out.push('{');
            let mut first = true;
            for k in arena.js_keys(*o) {
                if !first {
                    out.push(',');
                }
                first = false;
                out.push_str(&oxyaml_syntax::json_stringify(&k));
                out.push(':');
                if let Some(x) = arena.obj(*o).get(&k) {
                    stringify(arena, x, depth + 1, out);
                }
            }
            out.push('}');
        }
    }
}

/// An arena value as `serde_json` (for `Problem.data`).
pub(crate) fn val_to_json(arena: &Arena, v: &Val, depth: usize) -> serde_json::Value {
    use serde_json::Value;
    if depth > 64 {
        return Value::Null;
    }
    match v {
        Val::Null => Value::Null,
        Val::Bool(b) => Value::Bool(*b),
        Val::Num(n) => Value::Number(n.clone()),
        Val::Str(s) => Value::String(s.to_string()),
        Val::Arr(a) => Value::Array(
            arena
                .arr(*a)
                .iter()
                .map(|x| val_to_json(arena, x, depth + 1))
                .collect(),
        ),
        Val::Obj(o) => Value::Object(
            arena
                .js_keys(*o)
                .iter()
                .filter_map(|k| {
                    arena
                        .obj(*o)
                        .get(k)
                        .map(|x| (k.to_string(), val_to_json(arena, x, depth + 1)))
                })
                .collect(),
        ),
    }
}

/// `floatSafeRemainder(val, step)` (`utils/math.js`).
pub(crate) fn float_safe_remainder(val: f64, step: f64) -> f64 {
    let decimals = |x: f64| -> usize {
        number_to_string(x)
            .split('.')
            .nth(1)
            .map_or(0, |s| s.encode_utf16().count())
    };
    let dec = decimals(val).max(decimals(step));
    let int_of = |x: f64| -> f64 {
        // `toFixed` gives exponent notation from 1e21, which `parseInt` reads up to the `e`.
        let fixed = if x.abs() >= 1e21 || !x.is_finite() {
            number_to_string(x)
        } else {
            format!("{x:.dec$}")
        };
        parse_int(&fixed.replace('.', ""))
    };
    let exp = i32::try_from(dec).unwrap_or(i32::MAX);
    (int_of(val) % int_of(step)) / 10f64.powi(exp)
}

/// JS `parseInt(s)` (radix 10).
fn parse_int(s: &str) -> f64 {
    let (neg, body) = s.strip_prefix('-').map_or((false, s), |r| (true, r));
    let digits: String = body.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return f64::NAN;
    }
    let v = digits.parse::<f64>().unwrap_or(f64::NAN);
    if neg { -v } else { v }
}
