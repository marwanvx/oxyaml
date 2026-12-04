//! Port of `compose/resolve-flow-scalar.js`.
//!
//! JS strings are UTF-16: the double-quoted resolver works on code units, so escapes, lone surrogates and the
//! `source.length` arithmetic of upstream behave identically. Error offsets are converted back to bytes.

use super::resolve_end::resolve_end;
use super::{Pos, Res, Sink, Thrown};
use crate::cst::{Scalar, Ty};
use crate::errors::{self, ErrorCode};
use crate::js::JsString;
use crate::nodes::ScalarStyle;
use std::borrow::Cow;

pub(crate) enum ScalarText<'a> {
    Borrowed(&'a str),
    Decoded(JsString),
}

impl ScalarText<'_> {
    pub(crate) fn to_lossy(&self) -> Cow<'_, str> {
        match self {
            Self::Borrowed(s) => Cow::Borrowed(s),
            Self::Decoded(s) => s.to_lossy(),
        }
    }

    pub(crate) fn into_owned(self) -> JsString {
        match self {
            Self::Borrowed(s) => JsString::Valid(s.to_owned()),
            Self::Decoded(s) => s,
        }
    }
}

/// What the scalar resolvers return: `{ value, type, comment, range }`.
pub(crate) struct Resolved<'a> {
    pub value: ScalarText<'a>,
    pub style: Option<ScalarStyle>,
    pub comment: String,
    pub range: [usize; 3],
}

pub(crate) fn resolve_flow_scalar<'a>(
    scalar: &Scalar<'a>,
    strict: bool,
    sink: &mut Sink<'_>,
) -> Res<Resolved<'a>> {
    let offset = scalar.offset;
    let source = scalar.source;
    let (style, value) = match scalar.ty {
        Ty::Scalar => (ScalarStyle::Plain, plain_value(source, offset, sink)),
        Ty::SingleQuotedScalar => (
            ScalarStyle::QuoteSingle,
            single_quoted_value(source, offset, sink),
        ),
        Ty::DoubleQuotedScalar => (
            ScalarStyle::QuoteDouble,
            double_quoted_value(source, offset, sink)?,
        ),
        ty => {
            sink.error(
                Pos::Span(offset, offset + source.len()),
                ErrorCode::UnexpectedToken,
                errors::expected_flow_scalar(ty.as_str()),
            );
            return Ok(Resolved {
                value: ScalarText::Borrowed(""),
                style: None,
                comment: String::new(),
                range: [offset, offset + source.len(), offset + source.len()],
            });
        }
    };
    let value_end = offset + source.len();
    let (comment, end) = resolve_end(scalar.end.as_deref(), value_end, strict, sink);
    Ok(Resolved {
        value,
        style: Some(style),
        comment,
        range: [offset, value_end, end],
    })
}

fn plain_value<'a>(source: &'a str, offset: usize, sink: &mut Sink<'_>) -> ScalarText<'a> {
    let bad_char = match source.chars().next() {
        Some('\t') => "a tab character".to_owned(),
        Some(',') => "flow indicator character ,".to_owned(),
        Some('%') => "directive indicator character %".to_owned(),
        Some(c @ ('|' | '>')) => format!("block scalar indicator {c}"),
        Some(c @ ('@' | '`')) => format!("reserved character {c}"),
        _ => String::new(),
    };
    if !bad_char.is_empty() {
        sink.error(
            Pos::At(offset),
            ErrorCode::BadScalarStart,
            errors::plain_bad_start(&bad_char),
        );
    }
    match source.find('\n') {
        Some(first_nl) => ScalarText::Decoded(JsString::Valid(fold_lines(source, first_nl))),
        None => ScalarText::Borrowed(source),
    }
}

fn single_quoted_value<'a>(source: &'a str, offset: usize, sink: &mut Sink<'_>) -> ScalarText<'a> {
    if let Some(body) = source.strip_prefix('\'').and_then(|s| s.strip_suffix('\''))
        && !body.bytes().any(|c| matches!(c, b'\'' | b'\n'))
    {
        return ScalarText::Borrowed(body);
    }
    if !source.ends_with('\'') || source.len() == 1 {
        sink.error(
            Pos::At(offset + source.len()),
            ErrorCode::MissingChar,
            errors::MISSING_SINGLE_QUOTE,
        );
    }
    // source.slice(1, -1) drops the last UTF-16 unit: for a final astral character that leaves its high surrogate.
    let mut lone_high = None;
    let body = if source.len() < 2 {
        ""
    } else {
        let last = source.chars().next_back().unwrap_or('\'');
        let cut = source.len() - last.len_utf8();
        if last.len_utf8() == 4 {
            let mut u = [0u16; 2];
            last.encode_utf16(&mut u);
            lone_high = Some(u[0]);
        }
        &source[1..cut.max(1)]
    };
    let folded = match body.find('\n') {
        Some(first_nl) => fold_lines(body, first_nl).replace("''", "'"),
        None => body.replace("''", "'"),
    };
    ScalarText::Decoded(match lone_high {
        None => JsString::Valid(folded),
        Some(hi) => {
            let mut units: Vec<u16> = folded.encode_utf16().collect();
            units.push(hi);
            JsString::Lone(units)
        }
    })
}

/// `foldLines(source)`: the sticky regexes of upstream, by hand. A line's content is trimmed of the white space
/// around it (leading only after the first line) and of one trailing `\r`.
fn fold_lines(source: &str, first_nl: usize) -> String {
    let b = source.as_bytes();
    let mut end = first_nl;
    if end > 0 && b[end - 1] == b'\r' {
        end -= 1;
    }
    while end > 0 && matches!(b[end - 1], b' ' | b'\t') {
        end -= 1;
    }
    let mut res = String::from(&source[..end]);
    let mut sep = " ";
    let mut pos = first_nl + 1;
    while let Some(rel) = source[pos..].find('\n') {
        let nl = pos + rel;
        let line = &source[pos..nl];
        let lb = line.as_bytes();
        let mut s = 0;
        while s < lb.len() && matches!(lb[s], b' ' | b'\t') {
            s += 1;
        }
        let mut e = lb.len();
        if e > s && lb[e - 1] == b'\r' {
            e -= 1;
        }
        while e > s && matches!(lb[e - 1], b' ' | b'\t') {
            e -= 1;
        }
        let content = &line[s..e];
        if content.is_empty() {
            if sep == "\n" {
                res.push('\n');
            } else {
                sep = "\n";
            }
        } else {
            res.push_str(sep);
            res.push_str(content);
            sep = " ";
        }
        pos = nl + 1;
    }
    let rest = source[pos..].trim_start_matches([' ', '\t']);
    res.push_str(sep);
    res.push_str(rest);
    res
}

/// Byte offset in `source` of UTF-16 unit index `unit` (past the end: the end plus the excess; inside a pair: its end).
fn byte_of_unit(source: &str, unit: usize) -> usize {
    let mut units = 0;
    for (i, c) in source.char_indices() {
        if units >= unit {
            return i;
        }
        units += c.len_utf16();
        if units > unit {
            return i + c.len_utf8();
        }
    }
    source.len() + (unit - units)
}

/// `escapeCodes[next]`
fn escape_code(c: u16) -> Option<u16> {
    Some(match c {
        0x30 => 0,        // 0
        0x61 => 0x07,     // a
        0x62 => 0x08,     // b
        0x65 => 0x1b,     // e
        0x66 => 0x0c,     // f
        0x6e => 0x0a,     // n
        0x72 => 0x0d,     // r
        0x74 | 0x09 => 9, // t, tab
        0x76 => 0x0b,     // v
        0x4e => 0x85,     // N
        0x5f => 0xa0,     // _
        0x4c => 0x2028,   // L
        0x50 => 0x2029,   // P
        0x20 | 0x22 | 0x2f | 0x5c => c,
        _ => return None,
    })
}

const SP: u16 = 0x20;
const TAB: u16 = 0x09;
const LF: u16 = 0x0a;
const CR: u16 = 0x0d;

fn double_quoted_value<'a>(
    source: &'a str,
    offset: usize,
    sink: &mut Sink<'_>,
) -> Res<ScalarText<'a>> {
    if let Some(body) = source.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
        && !body.bytes().any(|c| matches!(c, b'\\' | b'\n' | b'\r'))
    {
        return Ok(ScalarText::Borrowed(body));
    }
    let src: Vec<u16> = source.encode_utf16().collect();
    let at = |i: usize| src.get(i).copied();
    let mut res: Vec<u16> = Vec::with_capacity(src.len());
    let mut i = 1;
    while i + 1 < src.len() {
        let ch = src[i];
        if ch == CR && at(i + 1) == Some(LF) {
            i += 1;
            continue;
        }
        if ch == LF {
            let (fold, off) = fold_newline(&src, i);
            res.extend(fold);
            i = off;
        } else if ch == 0x5c {
            i += 1;
            let next = at(i);
            let cc = next.and_then(escape_code);
            if let Some(cc) = cc {
                res.push(cc);
            } else if next == Some(LF) {
                // skip escaped newlines, but still trim the following line
                let mut n = at(i + 1);
                while n == Some(SP) || n == Some(TAB) {
                    i += 1;
                    n = at(i + 1);
                }
            } else if next == Some(CR) && at(i + 1) == Some(LF) {
                // skip escaped CRLF newlines, but still trim the following line
                i += 1;
                let mut n = at(i + 1);
                while n == Some(SP) || n == Some(TAB) {
                    i += 1;
                    n = at(i + 1);
                }
            } else if matches!(next, Some(0x78 | 0x75 | 0x55)) {
                let length = match next {
                    Some(0x78) => 2,
                    Some(0x75) => 4,
                    _ => 8,
                };
                res.extend(parse_char_code(source, &src, i + 1, length, offset, sink)?);
                i += length;
            } else {
                let raw = &src[i - 1..src.len().min(i + 1)];
                sink.error(
                    Pos::At(offset + byte_of_unit(source, i - 1)),
                    ErrorCode::BadDqEscape,
                    errors::invalid_escape(&String::from_utf16_lossy(raw)),
                );
                res.extend_from_slice(raw);
            }
        } else if ch == SP || ch == TAB {
            // trim trailing whitespace
            let ws_start = i;
            let mut next = at(i + 1);
            while next == Some(SP) || next == Some(TAB) {
                i += 1;
                next = at(i + 1);
            }
            if next != Some(LF) && !(next == Some(CR) && at(i + 2) == Some(LF)) {
                if i > ws_start {
                    res.extend_from_slice(&src[ws_start..=i]);
                } else {
                    res.push(ch);
                }
            }
        } else {
            res.push(ch);
        }
        i += 1;
    }
    if src.last() != Some(&0x22) || src.len() == 1 {
        sink.error(
            Pos::At(offset + source.len()),
            ErrorCode::MissingChar,
            errors::MISSING_DOUBLE_QUOTE,
        );
    }
    Ok(ScalarText::Decoded(JsString::from_units(res)))
}

/// `foldNewline(source, offset)`: a single newline folds to a space, N newlines to N - 1 newlines.
fn fold_newline(src: &[u16], mut offset: usize) -> (Vec<u16>, usize) {
    let mut fold = Vec::new();
    let mut ch = src.get(offset + 1).copied();
    while matches!(ch, Some(SP | TAB | LF | CR)) {
        if ch == Some(CR) && src.get(offset + 2) != Some(&LF) {
            break;
        }
        if ch == Some(LF) {
            fold.push(LF);
        }
        offset += 1;
        ch = src.get(offset + 1).copied();
    }
    if fold.is_empty() {
        fold.push(SP);
    }
    (fold, offset)
}

/// `parseCharCode(source, offset, length, onError)` with `String.fromCodePoint`.
fn parse_char_code(
    source: &str,
    src: &[u16],
    offset: usize,
    length: usize,
    base: usize,
    sink: &mut Sink<'_>,
) -> Res<Vec<u16>> {
    let digit = |c: u16| char::from_u32(u32::from(c)).and_then(|c| c.to_digit(16));
    let cc = &src[offset.min(src.len())..src.len().min(offset + length)];
    if cc.len() != length || cc.iter().any(|c| digit(*c).is_none()) {
        let raw = &src[offset - 2..src.len().min(offset + length)];
        sink.error(
            Pos::At(base + byte_of_unit(source, offset - 2)),
            ErrorCode::BadDqEscape,
            errors::invalid_escape(&String::from_utf16_lossy(raw)),
        );
        return Ok(raw.to_vec());
    }
    let code = cc
        .iter()
        .fold(0u64, |a, c| a * 16 + u64::from(digit(*c).unwrap_or(0)));
    if code > 0x10_FFFF {
        return Err(Thrown(errors::invalid_code_point(code)));
    }
    match u32::try_from(code).ok().and_then(char::from_u32) {
        Some(c) => {
            let mut b = [0u16; 2];
            Ok(c.encode_utf16(&mut b).to_vec())
        }
        // a surrogate code point: fromCodePoint yields that single code unit
        None => Ok(vec![u16::try_from(code).unwrap_or(0xfffd)]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dq(s: &str) -> (JsString, Vec<String>) {
        let mut sink = Sink::new(s);
        let v = double_quoted_value(s, 0, &mut sink).ok();
        (
            v.map_or_else(
                || JsString::Valid("<thrown>".into()),
                ScalarText::into_owned,
            ),
            sink.errors.into_iter().map(|e| e.message).collect(),
        )
    }

    #[test]
    fn escapes_and_surrogates() {
        assert_eq!(
            dq(r#""a\tb\x41é\U0001F600""#).0,
            JsString::Valid("a\tbA\u{e9}\u{1F600}".into())
        );
        // a surrogate pair written as two escapes is one character, a lone one is kept as a code unit
        assert_eq!(dq(r#""😀""#).0, JsString::Valid("\u{1F600}".into()));
        assert_eq!(dq(r#""\uD800""#).0, JsString::Lone(vec![0xD800]));
        assert_eq!(dq(r#""\uDE00x""#).0, JsString::Lone(vec![0xDE00, 0x78]));
    }

    #[test]
    fn bad_escapes_keep_the_raw_text() {
        let (v, errs) = dq(r#""\q\u12G4""#);
        assert_eq!(v, JsString::Valid("\\q\\u12G4".into()));
        assert_eq!(
            errs,
            [
                "Invalid escape sequence \\q",
                "Invalid escape sequence \\u12G4"
            ]
        );
    }

    #[test]
    fn code_point_out_of_range_throws_the_v8_message() {
        let s = r#""\U00110000""#;
        let mut sink = Sink::new(s);
        let Err(Thrown(m)) = double_quoted_value(s, 0, &mut sink) else {
            panic!("should throw")
        };
        assert_eq!(m, "Invalid code point 1114112");
    }

    #[test]
    fn folding() {
        let mut sink = Sink::new("");
        let plain = |text, sink: &mut Sink<'_>| plain_value(text, 0, sink).into_owned();
        assert_eq!(
            plain("a  \n  b\n\n c \nd", &mut sink),
            JsString::Valid("a b\nc d".into())
        );
        assert_eq!(dq("\"a \n b\\\n   c\"").0, JsString::Valid("a bc".into()));
        assert_eq!(
            plain("no newline ", &mut sink),
            JsString::Valid("no newline ".into())
        );
    }

    #[test]
    fn unterminated_quotes_drop_the_last_unit() {
        let mut sink = Sink::new("");
        assert_eq!(
            single_quoted_value("'ab", 0, &mut sink).into_owned(),
            JsString::Valid("a".into())
        );
        assert_eq!(
            single_quoted_value("'\u{1F600}", 0, &mut sink).into_owned(),
            JsString::Lone(vec![0xD83D])
        );
        assert_eq!(dq("\"\u{1F600}").0, JsString::Lone(vec![0xD83D]));
    }
}
