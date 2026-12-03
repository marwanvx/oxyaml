//! The JavaScript semantics the composer depends on: strings are UTF-16 and may hold lone surrogates,
//! `trim`, `parseInt`, `JSON.stringify` and `decodeURIComponent` behave as in V8 (the engine the oracle runs on).

use std::fmt::Write;

/// A JS string: a Rust string, or the UTF-16 units of a string that holds an unpaired surrogate (which
/// `"\\uD800"` produces and a Rust `String` cannot hold).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JsString {
    Valid(String),
    /// UTF-16 code units; at least one unit is an unpaired surrogate.
    Lone(Vec<u16>),
}

impl JsString {
    /// Builds a JS string from UTF-16 units, pairing surrogates as JS does when it concatenates them.
    #[must_use]
    pub fn from_units(units: Vec<u16>) -> Self {
        match String::from_utf16(&units) {
            Ok(s) => JsString::Valid(s),
            Err(_) => JsString::Lone(units),
        }
    }

    /// The text with every unpaired surrogate replaced by U+FFFD (what the tag regexes see; none of them can match it).
    #[must_use]
    pub fn to_lossy(&self) -> std::borrow::Cow<'_, str> {
        match self {
            JsString::Valid(s) => std::borrow::Cow::Borrowed(s),
            JsString::Lone(u) => std::borrow::Cow::Owned(String::from_utf16_lossy(u)),
        }
    }

    /// The UTF-16 code units of the string.
    #[must_use]
    pub fn to_units(&self) -> Vec<u16> {
        match self {
            JsString::Valid(s) => s.encode_utf16().collect(),
            JsString::Lone(u) => u.clone(),
        }
    }

    /// `value.length === 0`.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        match self {
            JsString::Valid(s) => s.is_empty(),
            JsString::Lone(u) => u.is_empty(),
        }
    }
}

/// JS `WhiteSpace` or `LineTerminator` (what `String.prototype.trim` strips). Rust's `char::is_whitespace`
/// differs (U+0085 is whitespace there, U+FEFF is not).
#[must_use]
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\u{9}'..='\u{d}'
            | ' '
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

/// `s.trim()`
#[must_use]
pub fn trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// Byte length of the character at byte offset `n`, or 1 when `n` is at or past the end (or inside a character):
/// the byte equivalent of eemeli's `[n, n + 1]` UTF-16 range for a single offset.
#[must_use]
pub fn char_len_at(text: &str, n: usize) -> usize {
    text.get(n..)
        .and_then(|t| t.chars().next())
        .map_or(1, char::len_utf8)
}

/// `JSON.stringify(s)` for a string without unpaired surrogates.
#[must_use]
pub fn json_stringify(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `decodeURIComponent(s)`; `Err` is V8's `URIError: URI malformed`.
///
/// # Errors
/// A `%` not followed by two hex digits, or percent-encoded bytes that are not valid UTF-8.
#[allow(clippy::result_unit_err)] // V8 has one failure: URIError "URI malformed"
pub fn decode_uri_component(input: &str) -> Result<String, ()> {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut pos = 0;
    let hex = |at: usize| -> Option<u8> {
        let hi = bytes.get(at + 1).and_then(|c| (*c as char).to_digit(16))?;
        let lo = bytes.get(at + 2).and_then(|c| (*c as char).to_digit(16))?;
        u8::try_from(hi * 16 + lo).ok()
    };
    while pos < bytes.len() {
        if bytes[pos] != b'%' {
            // copy one whole character
            let c = input.get(pos..).and_then(|t| t.chars().next()).ok_or(())?;
            out.push(c);
            pos += c.len_utf8();
            continue;
        }
        let first = hex(pos).ok_or(())?;
        pos += 3;
        if first < 0x80 {
            out.push(first as char);
            continue;
        }
        let n = first.leading_ones() as usize;
        if !(2..=4).contains(&n) {
            return Err(());
        }
        let mut seq = vec![first];
        for _ in 1..n {
            if bytes.get(pos) != Some(&b'%') {
                return Err(());
            }
            let next = hex(pos).ok_or(())?;
            if next & 0xc0 != 0x80 {
                return Err(());
            }
            seq.push(next);
            pos += 3;
        }
        out.push_str(std::str::from_utf8(&seq).map_err(|_| ())?);
    }
    Ok(out)
}

/// `percentDecode` in `vscode-uri` `src/uri.ts`.
#[must_use]
pub fn percent_decode(input: &str) -> String {
    if !input.contains('%') {
        return input.to_owned();
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_alphanumeric()
            && bytes[i + 2].is_ascii_alphanumeric()
        {
            let start = i;
            while i + 2 < bytes.len()
                && bytes[i] == b'%'
                && bytes[i + 1].is_ascii_alphanumeric()
                && bytes[i + 2].is_ascii_alphanumeric()
            {
                i += 3;
            }
            decode_uri_component_graceful(&input[start..i], &mut out);
        } else {
            let ch = input[i..].chars().next().unwrap_or_default();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// `decodeURIComponentGraceful` in `vscode-uri` `src/uri.ts` leaves triplets up through the last
/// decoding error literal. Finding the valid suffix avoids recursive retries on untrusted input.
fn decode_uri_component_graceful(hex_run: &str, out: &mut String) {
    let bytes: Vec<_> = hex_run
        .as_bytes()
        .as_chunks::<3>()
        .0
        .iter()
        .map(|triplet| {
            std::str::from_utf8(&triplet[1..])
                .ok()
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                .unwrap_or(0xff)
        })
        .collect();
    let suffix = bytes
        .utf8_chunks()
        .last()
        .filter(|chunk| chunk.invalid().is_empty())
        .map_or("", |chunk| chunk.valid());
    out.push_str(&hex_run[..hex_run.len() - suffix.len() * 3]);
    out.push_str(suffix);
}

/// The byte offset reached by moving `units` UTF-16 code units forward from byte offset `at` of `text` (upstream's
/// `offset += source.length` when `source` is not where the text continues). Past the end each unit counts one byte;
/// an index inside a surrogate pair is the end of the pair.
#[must_use]
pub fn advance_units(text: &str, at: usize, units: usize) -> usize {
    let mut pos = at;
    let mut left = units;
    let rest = text.get(at..).unwrap_or("");
    for ch in rest.chars() {
        if left == 0 {
            return pos;
        }
        pos += ch.len_utf8();
        left = left.saturating_sub(ch.len_utf16());
    }
    pos + left
}

/// A JavaScript primitive as far as the features can see one: a scalar value, a key, a `containerName`.
#[derive(Clone, PartialEq, Debug)]
pub enum JsValue {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(String),
}

impl JsValue {
    /// JS truthiness.
    #[must_use]
    pub fn truthy(&self) -> bool {
        match self {
            Self::Undefined | Self::Null => false,
            Self::Bool(b) => *b,
            Self::Number(n) => *n != 0.0 && !n.is_nan(),
            Self::String(s) => !s.is_empty(),
        }
    }

    /// JS `String(value)`.
    #[must_use]
    pub fn to_js_string(&self) -> String {
        match self {
            Self::Undefined => "undefined".to_owned(),
            Self::Null => "null".to_owned(),
            Self::Bool(b) => b.to_string(),
            Self::Number(n) => number_to_string(*n),
            Self::String(s) => s.clone(),
        }
    }
}

/// JS `Number::toString` (radix 10): shortest round-trip digits, exponent form from 1e21 and below 1e-6.
#[must_use]
pub fn number_to_string(v: f64) -> String {
    if v.is_nan() {
        return "NaN".to_owned();
    }
    if v == 0.0 {
        return "0".to_owned();
    }
    if v.is_infinite() {
        return if v < 0.0 { "-Infinity" } else { "Infinity" }.to_owned();
    }
    // "d.ddde<exp>" with the shortest digits that round-trip
    let sci = format!("{:e}", v.abs());
    let (mant, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let digits: String = mant.chars().filter(char::is_ascii_digit).collect();
    let n: i32 = exp.parse::<i32>().unwrap_or(0) + 1; // position of the decimal point relative to the digits
    let k = i32::try_from(digits.len()).unwrap_or(0);
    let mut out = String::new();
    if v < 0.0 {
        out.push('-');
    }
    if k <= n && n <= 21 {
        out.push_str(&digits);
        out.push_str(&"0".repeat(usize::try_from(n - k).unwrap_or(0)));
    } else if 0 < n && n <= 21 {
        let at = usize::try_from(n).unwrap_or(0);
        out.push_str(&digits[..at]);
        out.push('.');
        out.push_str(&digits[at..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        out.push_str(&"0".repeat(usize::try_from(-n).unwrap_or(0)));
        out.push_str(&digits);
    } else {
        let e = n - 1;
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        out.push(if e < 0 { '-' } else { '+' });
        out.push_str(&e.abs().to_string());
    }
    out
}

/// `parseInt(digits, radix)` for a non-empty string of valid digits of `radix` (10, 8 or 16), with the sign
/// applied by the caller. V8 skips leading zeros, rounds radix 8/16 results to nearest-even and parses radix 10
/// as a correctly rounded decimal, so values past 2^53 round exactly as in the oracle.
#[must_use]
pub fn parse_int_digits(digits: &str, radix: u32, negative: bool) -> f64 {
    let d = digits.trim_start_matches('0');
    let v = if d.is_empty() {
        0.0
    } else if radix == 10 {
        d.parse::<f64>().unwrap_or(f64::INFINITY)
    } else {
        parse_pow2(
            d,
            match radix {
                16 => 4,
                8 => 3,
                _ => 1,
            },
        )
    };
    if negative { -v } else { v }
}

#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::cast_possible_truncation
)]
fn parse_pow2(d: &str, bits: u32) -> f64 {
    // All the bits of the number, most significant first, without leading zero bits.
    let mut all: Vec<bool> = Vec::with_capacity(d.len() * bits as usize);
    for (k, c) in d.chars().enumerate() {
        let v = c.to_digit(16).unwrap_or(0);
        for shift in (0..bits).rev() {
            let bit = (v >> shift) & 1 == 1;
            if k == 0 && all.is_empty() && !bit {
                continue;
            }
            all.push(bit);
        }
    }
    let total = all.len();
    let mut mant: u64 = 0;
    for bit in all.iter().take(53) {
        mant = (mant << 1) | u64::from(*bit);
    }
    if total <= 53 {
        return mant as f64;
    }
    let round = all.get(53).copied().unwrap_or(false);
    let sticky = all.iter().skip(54).any(|b| *b);
    if round && (sticky || mant & 1 == 1) {
        mant += 1;
    }
    let exp = i32::try_from(total - 53).unwrap_or(i32::MAX);
    (mant as f64) * 2f64.powi(exp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_int_matches_v8_rounding() {
        // expected values computed with node (V8) parseInt
        assert_eq!(parse_int_digits(&"0".repeat(400), 10, false), 0.0);
        assert_eq!(
            parse_int_digits(&format!("{}5", "0".repeat(400)), 10, false),
            5.0
        );
        assert_eq!(parse_int_digits(&"9".repeat(310), 10, false), f64::INFINITY);
        assert_eq!(
            parse_int_digits(&format!("1{}", "0".repeat(308)), 10, false),
            1e308
        );
        assert_eq!(
            parse_int_digits("fffffffffffffffff", 16, false),
            295_147_905_179_352_830_000.0
        );
        assert_eq!(
            parse_int_digits("20000000000001", 16, false),
            9_007_199_254_740_992.0
        );
        assert_eq!(
            parse_int_digits("20000000000003", 16, false),
            9_007_199_254_740_996.0
        );
        assert_eq!(
            parse_int_digits("1fffffffffffff8", 16, false),
            144_115_188_075_855_870.0
        );
        assert_eq!(
            parse_int_digits(&"7".repeat(30), 8, false),
            1.237_940_039_285_380_3e27
        );
        assert_eq!(parse_int_digits(&"f".repeat(300), 16, false), f64::INFINITY);
        assert!(parse_int_digits("0", 10, true).is_sign_negative());
    }

    #[test]
    fn number_formatting_follows_js() {
        for (v, s) in [
            (1.0, "1"),
            (-0.5, "-0.5"),
            (1e21, "1e+21"),
            (1e-7, "1e-7"),
            (123_456.789, "123456.789"),
            (1.5e300, "1.5e+300"),
            (0.000_001, "0.000001"),
            (f64::NAN, "NaN"),
            (100.0, "100"),
        ] {
            assert_eq!(number_to_string(v), s);
        }
    }

    #[test]
    fn trim_uses_js_whitespace() {
        assert_eq!(trim("\u{feff} a\u{a0}"), "a");
        assert_eq!(trim("\u{85}a"), "\u{85}a");
    }

    #[test]
    fn uri_decoding() {
        assert_eq!(
            decode_uri_component("a%20b%C3%A9").as_deref(),
            Ok("a b\u{e9}")
        );
        assert!(decode_uri_component("%").is_err());
        assert!(decode_uri_component("%C3").is_err());
        assert!(decode_uri_component("%C0%80").is_err());
        assert!(decode_uri_component("%ED%A0%80").is_err());
        assert_eq!(percent_decode("a%20b%C3%A9"), "a b\u{e9}");
        assert_eq!(percent_decode("%C3%ZZ%C3%A9"), "%C3%ZZ\u{e9}");
        assert_eq!(percent_decode("%F0%9F%98%80"), "😀");
        assert_eq!(percent_decode("%C3%20%C3%A9"), "%C3 \u{e9}");
        assert_eq!(percent_decode("%"), "%");
    }

    #[test]
    fn json_strings() {
        assert_eq!(
            json_stringify("a\"\\\n\u{1}\u{7f}\u{2028}"),
            "\"a\\\"\\\\\\n\\u0001\u{7f}\u{2028}\""
        );
    }
}
