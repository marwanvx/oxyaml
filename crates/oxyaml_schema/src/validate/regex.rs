//! JavaScript regular expressions on `fancy-regex` (Decision 5): `safeCreateUnicodeRegExp` and a translation of the
//! JS-only syntax (ASCII `\d`/`\w`, JS `.`, literal braces, `[` inside classes, `\u` escapes, identity escapes).
//! The translation is lenient like JS's non-`u` fallback; what still fails to compile counts as an invalid pattern.

use std::collections::HashMap;
use std::sync::Arc;

use fancy_regex::{Regex, RegexBuilder};

/// A compiled JS pattern.
#[derive(Debug)]
pub(crate) struct JsRegex(Regex);

impl JsRegex {
    /// `safeCreateUnicodeRegExp(pattern)` plus `extra_flags` (`i`, `m`, `s`); `None` when it does not compile.
    pub fn new(pattern: &str, extra_flags: &str) -> Option<JsRegex> {
        let (pattern, mut flags) = strip_inline_flags(pattern);
        for f in extra_flags.chars() {
            if !flags.contains(f) {
                flags.push(f);
            }
        }
        let body = translate(&pattern, flags.contains('s'))?;
        let source = if flags.is_empty() {
            body
        } else {
            format!("(?{flags}){body}")
        };
        RegexBuilder::new(&source).build().ok().map(JsRegex)
    }

    /// `regex.test(text)`. A pattern that runs into the backtracking limit counts as a match: no diagnostic.
    pub fn is_match(&self, text: &str) -> bool {
        self.is_match_checked(text).unwrap_or(true)
    }

    /// Like [`Self::is_match`], returning `Err(())` when `fancy-regex` hit its backtracking limit.
    pub fn is_match_checked(&self, text: &str) -> Result<bool, ()> {
        self.0.is_match(text).map_err(|_| ())
    }
}

/// Compiled patterns of one validator, by source text.
#[derive(Clone, Default, Debug)]
pub(crate) struct RegexCache(Arc<HashMap<String, Option<Arc<JsRegex>>>>);

impl RegexCache {
    pub fn get(&mut self, pattern: &str) -> Option<&JsRegex> {
        self.get_with_compiled(pattern).0
    }

    /// Returns the compiled regex and whether it was freshly compiled on this call.
    pub fn get_with_compiled(&mut self, pattern: &str) -> (Option<&JsRegex>, bool) {
        let compiled = if self.0.contains_key(pattern) {
            false
        } else {
            Arc::make_mut(&mut self.0)
                .insert(pattern.to_owned(), JsRegex::new(pattern, "").map(Arc::new));
            true
        };
        (self.0.get(pattern).and_then(Option::as_deref), compiled)
    }

    pub(super) fn same_patterns(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
            || (self.0.len() == other.0.len() && self.0.keys().all(|key| other.0.contains_key(key)))
    }
}

/// `pattern.replace(/\(\?([ims]+)\)/g, ...)`: the removed modifiers become flags.
fn strip_inline_flags(pattern: &str) -> (String, String) {
    let mut out = String::with_capacity(pattern.len());
    let mut flags = String::new();
    let mut rest = pattern;
    while let Some(at) = rest.find("(?") {
        let after = &rest[at + 2..];
        let n = after
            .bytes()
            .take_while(|b| matches!(b, b'i' | b'm' | b's'))
            .count();
        if n > 0 && after[n..].starts_with(')') {
            out.push_str(&rest[..at]);
            for f in after[..n].chars() {
                if !flags.contains(f) {
                    flags.push(f);
                }
            }
            rest = &after[n + 1..];
        } else {
            out.push_str(&rest[..at + 2]);
            rest = after;
        }
    }
    out.push_str(rest);
    (out, flags)
}

fn translate(src: &str, dot_all: bool) -> Option<String> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len() + 8);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        match c {
            '\\' => {
                let e = *chars.get(i)?;
                i += 1;
                escape(e, &chars, &mut i, &mut out, false)?;
            }
            '[' => i = class(&chars, i, &mut out)?,
            '.' if !dot_all => out.push_str(r"[^\n\r\x{2028}\x{2029}]"),
            '{' => match quantifier_len(&chars, i - 1) {
                Some(n) => {
                    out.extend(&chars[i - 1..i - 1 + n]);
                    i += n - 1;
                }
                None => out.push_str(r"\{"),
            },
            '}' => out.push_str(r"\}"),
            ']' => out.push_str(r"\]"),
            '(' => {
                // JS has no inline flags or other `(?` groups: `(?x)` is an invalid pattern
                if chars.get(i) == Some(&'?') {
                    match (chars.get(i + 1), chars.get(i + 2)) {
                        (Some(':' | '=' | '!'), _) | (Some('<'), Some('=' | '!')) => {}
                        (Some('<'), Some(c)) if c.is_alphabetic() || matches!(c, '_' | '$') => {}
                        _ => return None,
                    }
                }
                out.push('(');
            }
            c => out.push(c),
        }
    }
    Some(out)
}

/// The length of `{n}`, `{n,}` or `{n,m}` at `at`.
fn quantifier_len(chars: &[char], at: usize) -> Option<usize> {
    let mut j = at + 1;
    let digits = |j: &mut usize| {
        let s = *j;
        while chars.get(*j).is_some_and(char::is_ascii_digit) {
            *j += 1;
        }
        *j > s
    };
    if !digits(&mut j) {
        return None;
    }
    if chars.get(j) == Some(&',') {
        j += 1;
        digits(&mut j);
    }
    (chars.get(j) == Some(&'}')).then_some(j + 1 - at)
}

fn hex_run(chars: &[char], at: usize, n: usize) -> Option<u32> {
    let s: String = chars.get(at..at + n)?.iter().collect();
    s.bytes()
        .all(|b| b.is_ascii_hexdigit())
        .then(|| u32::from_str_radix(&s, 16).ok())?
}

/// One escape after the backslash (`e` already consumed); `i` points after `e`.
/// Returns `Some(true)` when it was a class escape (`\d`...), for the range check in classes.
fn escape(
    e: char,
    chars: &[char],
    i: &mut usize,
    out: &mut String,
    in_class: bool,
) -> Option<bool> {
    let mut class_escape = false;
    match e {
        'd' | 'w' | 's' => {
            class_escape = true;
            let body = match e {
                'd' => "0-9",
                'w' => "0-9A-Za-z_",
                _ => r"\s\x{FEFF}",
            };
            if in_class {
                out.push_str(body);
            } else {
                out.push_str(&format!("[{body}]"));
            }
        }
        'D' | 'W' | 'S' => {
            class_escape = true;
            if in_class {
                out.push('\\');
                out.push(e);
            } else {
                let body = match e {
                    'D' => "0-9",
                    'W' => "0-9A-Za-z_",
                    _ => r"\s\x{FEFF}",
                };
                out.push_str(&format!("[^{body}]"));
            }
        }
        'b' if in_class => out.push_str(r"\x08"),
        'b' | 'B' | 't' | 'n' | 'r' | 'f' => {
            out.push('\\');
            out.push(e);
        }
        'v' => out.push_str(r"\x0B"),
        '0' => out.push_str(r"\x00"),
        '1'..='9' if !in_class => {
            out.push('\\');
            out.push(e);
            while chars.get(*i).is_some_and(char::is_ascii_digit) {
                out.push(chars[*i]);
                *i += 1;
            }
        }
        'x' => match hex_run(chars, *i, 2) {
            Some(v) => {
                out.push_str(&format!("\\x{{{v:X}}}"));
                *i += 2;
            }
            None => out.push('x'),
        },
        'u' => {
            let code = if chars.get(*i) == Some(&'{') {
                let end = chars[*i..].iter().position(|c| *c == '}')? + *i;
                let s: String = chars[*i + 1..end].iter().collect();
                *i = end + 1;
                u32::from_str_radix(&s, 16).ok()?
            } else if let Some(v) = hex_run(chars, *i, 4) {
                *i += 4;
                if (0xD800..0xDC00).contains(&v)
                    && chars.get(*i) == Some(&'\\')
                    && chars.get(*i + 1) == Some(&'u')
                    && let Some(lo) = hex_run(chars, *i + 2, 4)
                    && (0xDC00..0xE000).contains(&lo)
                {
                    *i += 6;
                    0x10000 + ((v - 0xD800) << 10) + (lo - 0xDC00)
                } else {
                    v
                }
            } else {
                out.push('u');
                return Some(false);
            };
            // a lone surrogate cannot be matched in a Rust string
            let ch = char::from_u32(code).unwrap_or('\u{FFFD}');
            out.push_str(&format!("\\x{{{:X}}}", u32::from(ch)));
        }
        'c' => match chars.get(*i) {
            Some(l) if l.is_ascii_alphabetic() => {
                out.push_str(&format!("\\x{{{:X}}}", u32::from(*l) % 32));
                *i += 1;
            }
            _ => out.push_str(r"\\c"),
        },
        'k' if chars.get(*i) == Some(&'<') => out.push_str(r"\k"),
        'p' | 'P' if chars.get(*i) == Some(&'{') => {
            class_escape = true;
            let end = chars[*i..].iter().position(|c| *c == '}')? + *i;
            out.push('\\');
            out.push(e);
            out.extend(&chars[*i..=end]);
            *i = end + 1;
        }
        c if c.is_ascii_alphanumeric() => out.push(c),
        '<' | '>' => out.push(e),
        c if c.is_ascii() => {
            out.push('\\');
            out.push(c);
        }
        c => out.push(c),
    }
    Some(class_escape)
}

/// A character class; `i` points after the `[`. Returns the index after the closing `]`.
fn class(chars: &[char], mut i: usize, out: &mut String) -> Option<usize> {
    match (chars.get(i), chars.get(i + 1)) {
        (Some(']'), _) => {
            out.push_str("(?!)");
            return Some(i + 1);
        }
        (Some('^'), Some(']')) => {
            out.push_str(r"[\s\S]");
            return Some(i + 2);
        }
        _ => {}
    }
    out.push('[');
    if chars.get(i) == Some(&'^') {
        out.push('^');
        i += 1;
    }
    let mut prev_class_escape = false;
    let mut last_dash = false;
    loop {
        let c = *chars.get(i)?;
        i += 1;
        let mut this_class_escape = false;
        let mut this_dash = false;
        match c {
            ']' => {
                out.push(']');
                return Some(i);
            }
            '\\' => {
                let e = *chars.get(i)?;
                i += 1;
                if last_dash && matches!(e, 'd' | 'D' | 'w' | 'W' | 's' | 'S' | 'p' | 'P') {
                    out.pop();
                    out.push_str(r"\-");
                }
                this_class_escape = escape(e, chars, &mut i, out, true)?;
            }
            '-' => {
                if prev_class_escape && chars.get(i) != Some(&']') {
                    out.push_str(r"\-");
                } else {
                    out.push('-');
                    this_dash = true;
                }
            }
            '[' | '&' | '~' | '^' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
        prev_class_escape = this_class_escape;
        last_dash = this_dash;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(pattern: &str, text: &str) -> Option<bool> {
        JsRegex::new(pattern, "").map(|r| r.is_match(text))
    }

    #[test]
    fn js_semantics() {
        assert_eq!(m(r"^\d+$", "123"), Some(true));
        assert_eq!(m(r"^\d+$", "\u{0663}"), Some(false), "\\d is ASCII");
        assert_eq!(m(r"^a.b$", "a\nb"), Some(false));
        assert_eq!(m(r"^[\w-.]+$", "a-b.c"), Some(true));
        assert_eq!(m(r"^[^\]\[]+$", "ab"), Some(true));
        assert_eq!(
            m(r"^a{,3}$", "a{,3}"),
            Some(true),
            "not a quantifier: literal"
        );
        assert_eq!(m(r"^\u{1F600}$", "\u{1F600}"), Some(true));
        assert_eq!(m(r"(?i)^abc$", "ABC"), Some(true));
        assert_eq!(m(r"^(?=a)\w+$", "abc"), Some(true));
        assert_eq!(m(r"^(a)\1$", "aa"), Some(true));
        assert_eq!(m(r"^\p{Lu}+$", "AB"), Some(true));
        assert_eq!(m(r"^\/\-\_$", "/-_"), Some(true));
        assert_eq!(m("(", "x"), None, "invalid pattern");
    }
}
