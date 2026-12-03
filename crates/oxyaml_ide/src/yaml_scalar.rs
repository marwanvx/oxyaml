//! YAML scalar quoting and `yaml.stringify(v, null, 2)` helpers.
//!
//! `to_yaml_string_scalar`: port of `utils/yamlScalar.js`.
//! `stringify_yaml`: port of the subset of eemeli/yaml 2.8.3 `stringify/` used by hover (`examples` and `hoverAnchor`).

use std::fmt::Write as _;
use std::sync::OnceLock;

use indexmap::IndexMap;
use oxyaml_schema::{Arena, Val};
use oxyaml_syntax::schema::{Schema as YamlTagSchema, TagDefault};
use oxyaml_syntax::{MAX_DEPTH, Version, is_js_space, json_stringify, number_to_string};

pub(crate) fn number_as_text(value: &serde_json::Number) -> String {
    value
        .as_f64()
        .map_or_else(|| value.to_string(), number_to_string)
}

pub(crate) fn val_as_scalar_text(value: &Val) -> Option<String> {
    match value {
        Val::Null => Some("null".to_owned()),
        Val::Bool(value) => Some(value.to_string()),
        Val::Num(value) => Some(number_as_text(value)),
        Val::Str(value) => Some(value.to_string()),
        Val::Obj(_) | Val::Arr(_) => None,
    }
}

pub(crate) fn js_value_as_string(arena: &Arena, value: &Val) -> String {
    fn append(arena: &Arena, value: &Val, depth: usize, output: &mut String) {
        if depth >= MAX_DEPTH {
            return;
        }
        match value {
            Val::Obj(_) => output.push_str("[object Object]"),
            Val::Arr(items) => {
                for (index, item) in arena.arr(*items).iter().enumerate() {
                    if index > 0 {
                        output.push(',');
                    }
                    if !matches!(item, Val::Null) {
                        append(arena, item, depth + 1, output);
                    }
                }
            }
            _ => output.push_str(&val_as_scalar_text(value).unwrap_or_default()),
        }
    }

    let mut output = String::new();
    append(arena, value, 0, &mut output);
    output
}

/// `toYamlStringScalar(s, preferSingleQuote)` (`utils/yamlScalar.js`).
#[must_use]
pub(crate) fn to_yaml_string_scalar(s: &str, prefer_single_quote: bool) -> String {
    let quote = if prefer_single_quote { '\'' } else { '"' };

    if s.is_empty() {
        return format!("{quote}{quote}");
    }
    if s == "\"" {
        return "\"\\\"\"".to_owned();
    }
    if s == "\"\"" {
        return "\"\\\"\\\"\"".to_owned();
    }
    if s == "''" {
        return "\"''\"".to_owned();
    }
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        return s.to_owned();
    }
    if s.contains(['"', '\\']) {
        return json_stringify(s);
    }
    if matches!(
        s.to_ascii_lowercase().as_str(),
        "on" | "off" | "true" | "false" | "yes" | "no" | "null" | "~"
    ) {
        return format!("{quote}{s}{quote}");
    }
    if is_yaml_numeric_string(s) {
        return format!("\"{s}\"");
    }

    let needs_quote = s.chars().next().is_some_and(is_js_space)
        || s.chars().next_back().is_some_and(is_js_space)
        || has_comment_indicator(s)
        || s.starts_with([
            ']', '[', '{', '}', '#', '&', '*', '!', '|', '>', '\'', '"', '%', '@', '`',
        ])
        || starts_with_indicator_space_or_end(s)
        || has_mapping_colon(s)
        || s.contains(['\n', '\t', '\r']);

    if needs_quote {
        return quote_scalar(s, prefer_single_quote);
    }

    s.to_owned()
}

fn quote_scalar(s: &str, prefer_single_quote: bool) -> String {
    if prefer_single_quote {
        format!("'{}'", s.replace('\'', "''"))
    } else {
        json_stringify(s)
    }
}

fn is_yaml_numeric_string(s: &str) -> bool {
    is_decimal_number(s)
        || s.strip_prefix("0x")
            .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_hexdigit()))
        || s.strip_prefix("0o")
            .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| (b'0'..=b'7').contains(&b)))
        || s.strip_prefix('0')
            .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| (b'0'..=b'7').contains(&b)))
}

fn is_decimal_number(s: &str) -> bool {
    let s = s.strip_prefix('-').unwrap_or(s);
    let mut rest = if let Some(after) = s.strip_prefix('0') {
        after
    } else if s
        .as_bytes()
        .first()
        .is_some_and(|b| (b'1'..=b'9').contains(b))
    {
        let len = s.bytes().take_while(u8::is_ascii_digit).count();
        &s[len..]
    } else {
        return false;
    };
    if let Some(after_dot) = rest.strip_prefix('.') {
        let len = after_dot.bytes().take_while(u8::is_ascii_digit).count();
        if len == 0 {
            return false;
        }
        rest = &after_dot[len..];
    }
    if let Some(after_e) = rest.strip_prefix(['e', 'E']) {
        let after_sign = after_e.strip_prefix(['+', '-']).unwrap_or(after_e);
        if after_sign.is_empty() || !after_sign.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        return true;
    }
    rest.is_empty()
}

fn has_comment_indicator(s: &str) -> bool {
    let mut prev_space = true;
    for c in s.chars() {
        if c == '#' && prev_space {
            return true;
        }
        prev_space = is_js_space(c);
    }
    false
}

fn starts_with_indicator_space_or_end(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some('-' | '?' | ':')) && chars.next().is_none_or(is_js_space)
}

fn has_mapping_colon(s: &str) -> bool {
    let mut prev: Option<char> = None;
    for (idx, ch) in s.char_indices() {
        if ch == ':' && prev != Some(':') {
            let next = s[idx + 1..].chars().next();
            if next.is_none_or(is_js_space) {
                return true;
            }
        }
        prev = Some(ch);
    }
    false
}

/// A plain JS value for `yaml.stringify(v, null, 2)`.
#[derive(Clone, Debug)]
pub(crate) enum YamlVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<YamlVal>),
    Obj(IndexMap<String, YamlVal>),
}

impl YamlVal {
    pub(crate) fn from_schema(arena: &Arena, val: &Val) -> Self {
        Self::from_schema_bounded(arena, val, 0)
    }

    fn from_schema_bounded(arena: &Arena, val: &Val, depth: usize) -> Self {
        if depth > 64 {
            return Self::Null;
        }
        match val {
            Val::Null => Self::Null,
            Val::Bool(b) => Self::Bool(*b),
            Val::Num(n) => Self::Num(n.as_f64().unwrap_or(f64::NAN)),
            Val::Str(s) => Self::Str(s.to_string()),
            Val::Arr(a) => Self::Arr(
                arena
                    .arr(*a)
                    .iter()
                    .map(|item| Self::from_schema_bounded(arena, item, depth + 1))
                    .collect(),
            ),
            Val::Obj(o) => {
                let mut map = IndexMap::new();
                for k in arena.js_keys(*o) {
                    if let Some(v) = arena.obj(*o).get(&k) {
                        map.insert(
                            k.to_string(),
                            Self::from_schema_bounded(arena, v, depth + 1),
                        );
                    }
                }
                Self::Obj(map)
            }
        }
    }
}

/// `stringify(value, null, 2)` of eemeli/yaml 2.8.3 (with a trailing newline).
#[must_use]
pub(crate) fn stringify_yaml(value: &YamlVal) -> String {
    let mut out = stringify_node(value, 0, false);
    out.push('\n');
    out
}

fn indent_str(level: usize) -> String {
    "  ".repeat(level)
}

fn stringify_node(value: &YamlVal, indent: usize, implicit_key: bool) -> String {
    match value {
        YamlVal::Null => "null".to_owned(),
        YamlVal::Bool(b) => if *b { "true" } else { "false" }.to_owned(),
        YamlVal::Num(n) => {
            if n.is_nan() {
                ".nan".to_owned()
            } else if n.is_infinite() {
                if n.is_sign_negative() {
                    "-.inf".to_owned()
                } else {
                    ".inf".to_owned()
                }
            } else {
                number_to_string(*n)
            }
        }
        YamlVal::Str(s) => stringify_string(s, indent, implicit_key),
        YamlVal::Arr(items) => {
            if items.is_empty() {
                return "[]".to_owned();
            }
            let prefix_indent = indent_str(indent);
            let mut out = String::new();
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push('\n');
                    out.push_str(&prefix_indent);
                }
                out.push_str("- ");
                out.push_str(&stringify_node(item, indent + 1, false));
            }
            out
        }
        YamlVal::Obj(map) => {
            if map.is_empty() {
                return "{}".to_owned();
            }
            let keys = js_key_order(map);
            let prefix_indent = indent_str(indent);
            let child_indent = indent_str(indent + 1);
            let mut out = String::new();
            for (i, key) in keys.iter().enumerate() {
                if i > 0 {
                    out.push('\n');
                    out.push_str(&prefix_indent);
                }
                let val = &map[key.as_str()];
                let key_str = stringify_string(key, indent + 1, true);
                let explicit = key_str.len() > 1024;
                if explicit {
                    let _ = write!(out, "? {key_str}\n{prefix_indent}:");
                } else {
                    out.push_str(&key_str);
                    out.push(':');
                }
                let is_nonempty_collection = match val {
                    YamlVal::Arr(a) => !a.is_empty(),
                    YamlVal::Obj(o) => !o.is_empty(),
                    _ => false,
                };
                let val_str = stringify_node(val, indent + 1, false);
                if !explicit && is_nonempty_collection {
                    out.push('\n');
                    out.push_str(&child_indent);
                    out.push_str(&val_str);
                } else if val_str.is_empty() || val_str.starts_with('\n') {
                    out.push_str(&val_str);
                } else {
                    out.push(' ');
                    out.push_str(&val_str);
                }
            }
            out
        }
    }
}

fn js_key_order(map: &IndexMap<String, YamlVal>) -> Vec<String> {
    let mut indexed: Vec<(u32, String)> = Vec::new();
    let mut rest: Vec<String> = Vec::with_capacity(map.len());
    for k in map.keys() {
        let is_idx = !k.is_empty()
            && (k.len() == 1 || !k.starts_with('0'))
            && k.bytes().all(|b| b.is_ascii_digit());
        if is_idx
            && let Ok(i) = k.parse::<u32>()
            && i != u32::MAX
        {
            indexed.push((i, k.clone()));
            continue;
        }
        rest.push(k.clone());
    }
    indexed.sort_by_key(|(i, _)| *i);
    indexed.into_iter().map(|(_, k)| k).chain(rest).collect()
}

fn yaml_1_2_schema() -> &'static YamlTagSchema {
    static SCHEMA: OnceLock<YamlTagSchema> = OnceLock::new();
    SCHEMA.get_or_init(|| YamlTagSchema::new(Version::V1_2, &[]))
}

fn is_yaml_1_2_non_string(s: &str) -> bool {
    yaml_1_2_schema().tags.iter().any(|t| {
        t.default == TagDefault::Yes && t.tag != "tag:yaml.org,2002:str" && t.test(s) == Some(true)
    })
}

fn contains_document_marker(s: &str) -> bool {
    s.split('\n')
        .any(|line| line.starts_with('%') || line.starts_with("---") || line.starts_with("..."))
}

fn has_control_or_lone_char(s: &str) -> bool {
    s.chars().any(|c| {
        let u = c as u32;
        u <= 0x08 || u == 0x0b || (0x0c..=0x1f).contains(&u) || (0x7f..=0x9f).contains(&u)
    })
}

fn needs_quoted_plain(s: &str) -> bool {
    if s.is_empty() {
        return true;
    }
    if s.starts_with([
        '\n', '\t', ' ', ',', '[', ']', '{', '}', '#', '&', '*', '!', '|', '>', '\'', '"', '%',
        '@', '`',
    ]) {
        return true;
    }
    if matches!(s, "-" | "?") {
        return true;
    }
    if s.starts_with(['?', '-'])
        && s.as_bytes()
            .get(1)
            .is_some_and(|b| matches!(b, b' ' | b'\t'))
    {
        return true;
    }
    if s.ends_with(['\n', '\t', ' ', ':']) {
        return true;
    }
    let bytes = s.as_bytes();
    for i in 0..bytes.len() {
        let b = bytes[i];
        let next = bytes.get(i + 1).copied();
        if matches!(b, b'\n' | b':') && matches!(next, Some(b' ' | b'\t')) {
            return true;
        }
        if matches!(b, b' ' | b'\t') && next == Some(b'\n') {
            return true;
        }
        if matches!(b, b'\n' | b'\t' | b' ') && next == Some(b'#') {
            return true;
        }
    }
    false
}

fn stringify_string(s: &str, indent: usize, implicit_key: bool) -> String {
    if has_control_or_lone_char(s) {
        return double_quoted_string(s);
    }
    if implicit_key && s.contains('\n') {
        return double_quoted_string(s);
    }
    if needs_quoted_plain(s) {
        return if implicit_key || !s.contains('\n') {
            quoted_string(s, &indent_str(indent), implicit_key)
        } else {
            block_literal_string(s, indent)
        };
    }
    if !implicit_key && s.contains('\n') {
        return block_literal_string(s, indent);
    }
    if contains_document_marker(s) {
        if indent == 0 {
            return block_literal_string(s, 1);
        } else if implicit_key && indent == 1 {
            return double_quoted_string(s);
        }
    }
    if is_yaml_1_2_non_string(s) {
        return double_quoted_string(s);
    }
    let indent = indent_str(indent);
    let mut plain = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        plain.push(ch);
        if ch == '\n' {
            while chars.peek() == Some(&'\n') {
                plain.push(chars.next().unwrap_or('\n'));
            }
            plain.push('\n');
            plain.push_str(&indent);
        }
    }
    fold_flow_lines(&plain, &indent)
}

fn quoted_string(s: &str, indent: &str, implicit_key: bool) -> String {
    let has_double = s.contains('"');
    let has_single = s.contains('\'');
    if has_double && !has_single {
        single_quoted_string(s, indent, implicit_key)
    } else {
        double_quoted_string(s)
    }
}

fn single_quoted_string(s: &str, indent: &str, implicit_key: bool) -> String {
    if (implicit_key && s.contains('\n'))
        || s.contains(" \n")
        || s.contains("\t\n")
        || s.contains("\n ")
        || s.contains("\n\t")
    {
        return double_quoted_string(s);
    }
    let mut quoted = String::with_capacity(s.len() + 2);
    quoted.push('\'');
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        quoted.push(ch);
        if ch == '\'' {
            quoted.push('\'');
        }
        if ch == '\n' {
            while chars.peek() == Some(&'\n') {
                quoted.push(chars.next().unwrap_or('\n'));
            }
            quoted.push('\n');
            quoted.push_str(indent);
        }
    }
    quoted.push('\'');
    if implicit_key {
        quoted
    } else {
        fold_flow_lines(&quoted, indent)
    }
}

fn fold_flow_lines(text: &str, indent: &str) -> String {
    const LINE_WIDTH: usize = 80;
    const MIN_CONTENT_WIDTH: usize = 20;

    let indent_len = indent.encode_utf16().count();
    let units: Vec<u16> = text.encode_utf16().collect();
    let space = u16::from(b' ');
    let newline = u16::from(b'\n');
    let tab = u16::from(b'\t');
    let end_step = (1 + MIN_CONTENT_WIDTH).max(1 + LINE_WIDTH.saturating_sub(indent_len));
    if units.len() <= end_step {
        return text.to_owned();
    }

    let mut byte_at_unit = Vec::with_capacity(units.len() + 1);
    for (byte, ch) in text.char_indices() {
        for _ in 0..ch.len_utf16() {
            byte_at_unit.push(byte);
        }
    }
    byte_at_unit.push(text.len());

    let mut folds = Vec::new();
    let mut end = LINE_WIDTH.saturating_sub(indent_len);
    let mut split = None;
    let mut prev = None;
    for (i, ch) in units.iter().copied().enumerate() {
        if ch == newline {
            end = i + indent_len + end_step;
            split = None;
        } else {
            if ch == space && prev.is_some_and(|p| p != space && p != newline && p != tab) {
                let next = units.get(i + 1).copied();
                if next.is_some_and(|next| next != space && next != newline && next != tab) {
                    split = Some(i);
                }
            }
            if i >= end
                && let Some(split_at) = split.take()
            {
                folds.push(split_at);
                end = split_at + end_step;
            }
        }
        prev = Some(ch);
    }
    if folds.is_empty() {
        return text.to_owned();
    }

    let mut out = String::with_capacity(text.len() + folds.len() * (indent.len() + 1));
    let mut from = 0;
    for fold in folds {
        let byte = byte_at_unit[fold];
        out.push_str(&text[from..byte]);
        out.push('\n');
        out.push_str(indent);
        from = byte + 1;
    }
    out.push_str(&text[from..]);
    out
}

fn double_quoted_string(s: &str) -> String {
    let json = json_stringify(s);
    let mut out = String::with_capacity(json.len());
    let bytes = json.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && bytes.get(i + 1) == Some(&b'u') && i + 5 < bytes.len() {
            let code = &json[i + 2..i + 6];
            match code {
                "0000" => out.push_str("\\0"),
                "0007" => out.push_str("\\a"),
                "000b" => out.push_str("\\v"),
                "001b" => out.push_str("\\e"),
                "0085" => out.push_str("\\N"),
                "00a0" => out.push_str("\\_"),
                "2028" => out.push_str("\\L"),
                "2029" => out.push_str("\\P"),
                _ if code.starts_with("00") => {
                    out.push_str("\\x");
                    out.push_str(&code[2..]);
                }
                _ => out.push_str(&json[i..i + 6]),
            }
            i += 6;
        } else {
            let ch = json[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn block_literal_string(s: &str, indent: usize) -> String {
    if s.rsplit_once('\n')
        .is_some_and(|(_, last)| !last.is_empty() && last.bytes().all(|b| b == b' ' || b == b'\t'))
    {
        return double_quoted_string(s);
    }
    let indent_prefix = indent_str(indent);
    let end_start = s
        .rfind(|c: char| !matches!(c, '\n' | '\t' | ' '))
        .map_or(0, |idx| {
            idx + s[idx..].chars().next().map_or(1, char::len_utf8)
        });
    let mut body = &s[..end_start];
    let end = &s[end_start..];
    let chomp = match end.find('\n') {
        None => "-",
        Some(nl) if body.is_empty() || nl != end.len() - 1 => "+",
        Some(_) => "",
    };
    let end_trimmed = end.strip_suffix('\n').unwrap_or(end);
    let mut end_str = String::new();
    for ch in end_trimmed.chars() {
        end_str.push(ch);
        if ch == '\n' {
            end_str.push_str(&indent_prefix);
        }
    }
    let start_with_space = body.starts_with(' ');
    let mut start_nl_pos = None;
    let mut start_end = body.len();
    for (idx, ch) in body.char_indices() {
        if ch == ' ' {
            continue;
        }
        if ch == '\n' {
            start_nl_pos = Some(idx);
        } else {
            start_end = idx;
            break;
        }
    }
    let start_len = start_nl_pos.map_or(
        start_end,
        |nl| if nl < start_end { nl + 1 } else { start_end },
    );
    let start_slice = &body[..start_len];
    body = &body[start_len..];
    let start_str = start_slice.replace('\n', &format!("\n{indent_prefix}"));
    let indent_indicator = if start_with_space {
        if indent > 0 { "2" } else { "1" }
    } else {
        ""
    };
    let indented_body = body.replace('\n', &format!("\n{indent_prefix}"));
    format!("|{indent_indicator}{chomp}\n{indent_prefix}{start_str}{indented_body}{end_str}")
}
