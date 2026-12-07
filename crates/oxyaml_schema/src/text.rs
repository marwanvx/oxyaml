//! Schema text to arena values: yls's `loadSchema`, `loadJSONSchema`, `loadYAMLSchema` and `toLoadErrorReason`.

use std::collections::{HashMap, HashSet};

use oxyaml_syntax::{Node, NodeKind, ParseOptions, ScalarValue, is_js_space};

use crate::arena::{Arena, ArrRef, SchemaRef, Val};
use crate::id::{SchemaId, display_string};
use crate::{LoadError, ResolveDiagnostic, SCHEMA_RESOLVE_ERROR, SchemaLoader};

/// yls `UnresolvedSchema`: the parsed content (JSON `undefined` is never kept: it becomes `{}`) and its errors.
#[derive(Clone, Debug)]
pub(crate) struct Unresolved {
    pub schema: Val,
    pub errors: Vec<ResolveDiagnostic>,
}

fn diag(message: String, code: u32, related: &str) -> ResolveDiagnostic {
    ResolveDiagnostic {
        message,
        code,
        related_uri: Some(related.to_owned()),
    }
}

/// yls `toLoadErrorReason` for a thrown message.
pub(crate) fn load_error_reason(raw: &str) -> String {
    let parts: Vec<&str> = raw.split("Error: ").collect();
    let mut message = if parts.len() > 1 {
        let tail = parts[parts.len() - 1].trim();
        if tail.is_empty() {
            parts[..parts.len() - 1].join("Error: ")
        } else {
            tail.to_owned()
        }
    } else {
        raw.to_owned()
    };
    // /[.\s]*\bError:?$/
    let t = message.trim();
    let stripped = t.strip_suffix("Error:").or_else(|| t.strip_suffix("Error"));
    if let Some(s) = stripped
        && !s
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
    {
        message = s
            .trim_end_matches(|c: char| c == '.' || is_js_space(c))
            .to_owned();
    } else {
        message = t.to_owned();
    }
    if message.ends_with('.') {
        message.pop();
        message = message.trim_end().to_owned();
    }
    message
}

fn extname_is_yaml(uri: &str) -> bool {
    let path = uri.split(['?', '#']).next().unwrap_or(uri);
    let base = path.rsplit('/').next().unwrap_or(path);
    base.rfind('.')
        .filter(|i| *i > 0)
        .is_some_and(|i| matches!(&base[i..], ".yaml" | ".yml"))
}

/// jsonc-parser's lenient parse as far as yls uses it: comments are allowed, anything else invalid is an error.
enum Json {
    Ok(serde_json::Value),
    /// A syntax error; `container` is whether jsonc would still have returned a (partial, truthy) value.
    Err {
        line: usize,
        column: usize,
        container: bool,
    },
}

fn strip_comments(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    let mut in_str = false;
    while i < b.len() {
        let c = b[i];
        if in_str {
            out.push(c);
            if c == b'\\' && i + 1 < b.len() {
                out.push(b[i + 1]);
                i += 1;
            } else if c == b'"' {
                in_str = false;
            }
            i += 1;
        } else if c == b'"' {
            in_str = true;
            out.push(c);
            i += 1;
        } else if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' && b[i] != b'\r' {
                out.push(b' ');
                i += 1;
            }
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            let end = s[i + 2..].find("*/").map_or(b.len(), |e| i + 2 + e + 2);
            for &x in &b[i..end] {
                out.push(if x == b'\n' || x == b'\r' { x } else { b' ' });
            }
            i = end;
        } else {
            out.push(c);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

/// Parses a JSON Schema object or boolean with yls's JSONC comment handling.
#[must_use]
pub fn parse_schema_json(content: &str) -> Option<serde_json::Value> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    match parse_json(content) {
        Json::Ok(value) => Some(value),
        Json::Err { .. } => None,
    }
}

/// Parses a YAML stream into one JSON value per document (`Value::Null` for empty documents).
///
/// # Errors
/// Returns the first YAML syntax/compose error, or an error if a document contains cyclic aliases
/// or exceeds the maximum conversion depth.
pub fn parse_yaml_documents_json(content: &str) -> Result<Vec<serde_json::Value>, String> {
    let parsed = oxyaml_syntax::parse(content, &ParseOptions::default());
    let mut values = Vec::with_capacity(parsed.documents.len());
    for document in &parsed.documents {
        if let Some(error) = document.errors.first() {
            return Err(error.message.clone());
        }
        let Some(root) = document.contents.as_ref() else {
            values.push(serde_json::Value::Null);
            continue;
        };
        let mut arena = Arena::default();
        let value = yaml_to_val(&mut arena, root, &mut HashMap::new());
        let json = value_json(&arena, &value, &mut HashSet::new(), &mut HashSet::new(), 0)
            .ok_or_else(|| {
                "document contains cyclic aliases or exceeds maximum depth".to_owned()
            })?;
        values.push(json);
    }
    Ok(values)
}

/// Parses a schema as JSONC or, for `.yaml` and `.yml` URLs, as one YAML document.
#[must_use]
pub fn parse_schema_value(uri: &str, content: &str) -> Option<serde_json::Value> {
    if !extname_is_yaml(uri) {
        return parse_schema_json(content);
    }
    let parsed = oxyaml_syntax::parse(content, &ParseOptions::default());
    if parsed.documents.len() > 1
        || parsed
            .documents
            .iter()
            .any(|document| !document.errors.is_empty())
    {
        return None;
    }
    let Some(root) = parsed
        .documents
        .first()
        .and_then(|document| document.contents.as_ref())
    else {
        return Some(serde_json::Value::Null);
    };
    let mut arena = Arena::default();
    let value = yaml_to_val(&mut arena, root, &mut HashMap::new());
    value_json(&arena, &value, &mut HashSet::new(), &mut HashSet::new(), 0)
}

fn value_json(
    arena: &Arena,
    value: &Val,
    objects: &mut HashSet<SchemaRef>,
    arrays: &mut HashSet<ArrRef>,
    depth: usize,
) -> Option<serde_json::Value> {
    if depth > 128 {
        return None;
    }
    Some(match value {
        Val::Null => serde_json::Value::Null,
        Val::Bool(value) => serde_json::Value::Bool(*value),
        Val::Num(value) => serde_json::Value::Number(value.clone()),
        Val::Str(value) => serde_json::Value::String(value.to_string()),
        Val::Obj(reference) => {
            if !objects.insert(*reference) {
                return None;
            }
            let mut result = serde_json::Map::new();
            for key in arena.js_keys(*reference) {
                let value = arena.obj(*reference).get(&key)?;
                result.insert(
                    key.to_string(),
                    value_json(arena, value, objects, arrays, depth + 1)?,
                );
            }
            objects.remove(reference);
            serde_json::Value::Object(result)
        }
        Val::Arr(reference) => {
            if !arrays.insert(*reference) {
                return None;
            }
            let result = arena
                .arr(*reference)
                .iter()
                .map(|value| value_json(arena, value, objects, arrays, depth + 1))
                .collect::<Option<Vec<_>>>()?;
            arrays.remove(reference);
            serde_json::Value::Array(result)
        }
    })
}

fn parse_json(content: &str) -> Json {
    if let Ok(value) = serde_json::from_str(content) {
        return Json::Ok(value);
    }
    let cleaned = strip_comments(content);
    match serde_json::from_str::<serde_json::Value>(&cleaned) {
        Ok(v) => Json::Ok(v),
        Err(e) => Json::Err {
            line: e.line().max(1),
            // serde counts the columns read, jsonc's offset at the end of input is one past them
            column: e.column().max(1) + usize::from(e.is_eof()),
            container: cleaned.trim_start().starts_with(['{', '[']),
        },
    }
}

fn parse_error_message(url: &str, line: usize, column: usize) -> String {
    format!(
        "Unable to parse content from '{}': Parse error at line: {line} column: {column}",
        display_string(url)
    )
}

fn load_json(a: &mut Arena, url: &str, content: &str) -> Option<Unresolved> {
    let mut errors = Vec::new();
    let mut content = content;
    if content.starts_with('\u{feff}') {
        errors.push(diag(
            format!(
                "Problem reading content from '{}': UTF-8 with BOM detected, only UTF 8 is allowed.",
                display_string(url)
            ),
            SCHEMA_RESOLVE_ERROR,
            url,
        ));
        content = content.trim_start_matches(is_js_space);
    }
    match parse_json(content) {
        Json::Ok(serde_json::Value::Number(_)) => None,
        Json::Ok(v) => Some(Unresolved {
            schema: a.add_json(&v),
            errors,
        }),
        Json::Err {
            line,
            column,
            container,
        } => {
            if !container {
                return None;
            }
            // yls first records "Parse error at offset N", then loadSchema re-parses for the line and column
            let first = errors.first().map_or_else(
                || parse_error_message(url, line, column),
                |e| e.message.clone(),
            );
            let e = errors.first().map_or(SCHEMA_RESOLVE_ERROR, |e| e.code);
            let empty = Val::Obj(a.new_obj());
            Some(Unresolved {
                schema: empty,
                errors: vec![diag(first, e, url)],
            })
        }
    }
}

fn yaml_to_val(a: &mut Arena, node: &Node, anchors: &mut HashMap<String, Val>) -> Val {
    let val = match &node.kind {
        NodeKind::Scalar(s) => match &s.value {
            ScalarValue::Null | ScalarValue::Undefined => Val::Null,
            ScalarValue::Bool(b) => Val::Bool(*b),
            ScalarValue::Number(n) => serde_json::Number::from_f64(*n).map_or(Val::Null, |n| {
                // integral values print as JS integers
                #[allow(clippy::cast_possible_truncation)]
                if n.as_f64()
                    .is_some_and(|f| f.fract() == 0.0 && f.abs() < 9e15)
                {
                    Val::Num(serde_json::Number::from(n.as_f64().unwrap_or(0.0) as i64))
                } else {
                    Val::Num(n)
                }
            }),
            ScalarValue::String(s) => Val::str(s),
            ScalarValue::LoneSurrogateString(u) => Val::str(&String::from_utf16_lossy(u)),
            ScalarValue::Binary(_) | ScalarValue::Timestamp(_) | ScalarValue::MergeKey => {
                Val::str(&s.value.js_value().to_js_string())
            }
        },
        NodeKind::Alias(al) => return anchors.get(&al.source).cloned().unwrap_or(Val::Null),
        NodeKind::Seq(s) => {
            let id = a.new_arr(Vec::new());
            let me = Val::Arr(id);
            register_anchor(node, &me, anchors);
            let items: Vec<Val> = s.items.iter().map(|n| yaml_to_val(a, n, anchors)).collect();
            a.set_arr(id, items);
            return me;
        }
        NodeKind::Map(m) => {
            let id = a.new_obj();
            let me = Val::Obj(id);
            register_anchor(node, &me, anchors);
            for p in &m.items {
                let key = key_string(&p.key);
                let v = p
                    .value
                    .as_ref()
                    .map_or(Val::Null, |v| yaml_to_val(a, v, anchors));
                a.set(id, &key, v);
            }
            return me;
        }
        NodeKind::PairSeq(s) => {
            let id = a.new_arr(Vec::new());
            let me = Val::Arr(id);
            register_anchor(node, &me, anchors);
            let mut items = Vec::new();
            for p in &s.items {
                let o = a.new_obj();
                let v = p
                    .value
                    .as_ref()
                    .map_or(Val::Null, |v| yaml_to_val(a, v, anchors));
                a.set(o, &key_string(&p.key), v);
                items.push(Val::Obj(o));
            }
            a.set_arr(id, items);
            return me;
        }
    };
    register_anchor(node, &val, anchors);
    val
}

fn register_anchor(node: &Node, v: &Val, anchors: &mut HashMap<String, Val>) {
    if let Some(an) = &node.anchor {
        anchors.insert(an.name.clone(), v.clone());
    }
}

fn key_string(k: &Node) -> String {
    match &k.kind {
        NodeKind::Scalar(s) => s.value.js_value().to_js_string(),
        _ => "[object Object]".to_owned(),
    }
}

fn load_yaml(a: &mut Arena, url: &str, content: &str) -> Unresolved {
    let parsed = oxyaml_syntax::parse(content, &ParseOptions::default());
    let first_error = parsed
        .documents
        .iter()
        .find_map(|d| d.errors.first().map(|e| e.message.clone()));
    let message = if let Some(m) = first_error {
        Some(m)
    } else if parsed.documents.len() > 1 {
        Some("Source contains multiple documents; please use YAML.parseAllDocuments()".to_owned())
    } else {
        None
    };
    if let Some(m) = message {
        let empty = Val::Obj(a.new_obj());
        return Unresolved {
            schema: empty,
            errors: vec![diag(
                format!(
                    "Unable to parse content from '{}': {m}.",
                    display_string(url)
                ),
                SCHEMA_RESOLVE_ERROR,
                url,
            )],
        };
    }
    let schema = parsed
        .documents
        .first()
        .and_then(|d| d.contents.as_ref())
        .map_or(Val::Null, |n| yaml_to_val(a, n, &mut HashMap::new()));
    Unresolved {
        schema,
        errors: Vec::new(),
    }
}

/// yls `loadSchema(schemaUri)`.
pub(crate) fn load_schema(
    a: &mut Arena,
    loader: &dyn SchemaLoader,
    uri: &str,
    deadline: std::time::Instant,
) -> Unresolved {
    let id = SchemaId::new(uri);
    if let Some(schema) = loader.registered_schema(&id) {
        return Unresolved {
            schema: a.add_json(schema),
            errors: Vec::new(),
        };
    }
    let unresolved = load_text(a, loader, uri, loader.load_with_deadline(&id, deadline));
    if let Some(metadata) = loader.metadata(uri)
        && let Val::Obj(root) = unresolved.schema
    {
        for (keyword, value) in metadata {
            let value = a.add_json(value);
            a.set(root, keyword, value);
        }
    }
    unresolved
}

fn load_text(
    a: &mut Arena,
    loader: &dyn SchemaLoader,
    uri: &str,
    content: Result<String, LoadError>,
) -> Unresolved {
    let content = match content {
        Err(LoadError { message, code }) => {
            let reason = load_error_reason(&message);
            let loc = display_string(uri);
            let text = if reason.is_empty() {
                format!("Unable to load schema from '{loc}'.")
            } else {
                format!("Unable to load schema from '{loc}': {reason}.")
            };
            return failure(a, text, SCHEMA_RESOLVE_ERROR + u32::from(code), uri);
        }
        Ok(c) if c.is_empty() => {
            let text = format!(
                "Unable to load schema from '{}': No content.",
                display_string(uri)
            );
            return failure(a, text, SCHEMA_RESOLVE_ERROR, uri);
        }
        Ok(c) => c,
    };
    let mut un = if extname_is_yaml(uri) {
        load_yaml(a, uri, &content)
    } else {
        // jsonc gave undefined or a number: yls retries as YAML
        load_json(a, uri, &content).unwrap_or_else(|| load_yaml(a, uri, &content))
    };
    if loader.metadata(uri).is_none()
        && let Some(first) = un.errors.first().cloned()
    {
        let mut message = first.message;
        if message.to_lowercase().contains("parse")
            && let Json::Err {
                line,
                column,
                container: true,
            } = parse_json(&content)
        {
            message = parse_error_message(uri, line, column);
        }
        let empty = Val::Obj(a.new_obj());
        un = Unresolved {
            schema: empty,
            errors: vec![diag(message, first.code, uri)],
        };
    }
    un
}

fn failure(a: &mut Arena, message: String, code: u32, uri: &str) -> Unresolved {
    let empty = Val::Obj(a.new_obj());
    Unresolved {
        schema: empty,
        errors: vec![diag(message, code, uri)],
    }
}

#[cfg(test)]
mod tests {
    use super::parse_schema_value;

    #[test]
    fn schema_description_values_parse_jsonc_and_yaml() {
        assert_eq!(
            parse_schema_value("schema.json", "{ // comment\n \"title\": \"JSON\" }"),
            Some(serde_json::json!({"title": "JSON"})),
        );
        assert_eq!(
            parse_schema_value("schema.yaml", "title: YAML\nversions:\n  - v1\n"),
            Some(serde_json::json!({"title": "YAML", "versions": ["v1"]})),
        );
    }
}
