//! The `yaml-1.1` tags eemeli/yaml 2.8.3 resolves even in a YAML 1.2 document when written explicitly (its
//! `knownTags`): `!!binary`, `!!merge`, `!!omap`, `!!pairs`, `!!set`, `!!timestamp`. Port of the `resolve` parts of
//! `schema/yaml-1.1/{binary,merge,omap,pairs,set,timestamp}.js` (no stringify). The YAML 1.1 schema itself is task 1.3.

#![allow(
    clippy::many_single_char_names,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::collapsible_if,
    clippy::float_cmp
)]

use crate::errors;
use crate::js::JsString;
use crate::nodes::{Node, NodeKind, NodeRange, Pair, PairSeq, Scalar, ScalarSrcKind, ScalarValue};
use text_size::TextSize;

/// `Buffer.from(src, 'base64')` as Node decodes it: URL-safe and standard alphabets, anything else skipped,
/// `=` ends the data, a unit counts by its low byte (so a high surrogate acts as `=`), a partial group yields its whole bytes.
pub(crate) fn binary(src: &JsString) -> Vec<u8> {
    let mut sextets: Vec<u8> = Vec::new();
    for unit in src.to_units() {
        let c = (unit & 0xff) as u8;
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        sextets.push(v);
    }
    let mut out = Vec::with_capacity(sextets.len() * 3 / 4);
    for g in sextets.chunks(4) {
        out.push((g[0] << 2) | (g.get(1).copied().unwrap_or(0) >> 4));
        if let Some(b) = g.get(1) {
            if g.len() > 2 {
                out.push((b << 4) | (g[2] >> 2));
            }
        }
        if let (Some(c), Some(d)) = (g.get(2), g.get(3)) {
            out.push((c << 6) | d);
        }
    }
    // a group of one sextet carries no whole byte
    if sextets.len() % 4 == 1 {
        out.pop();
    }
    out
}

/// `schema/yaml-1.1/binary.js` in the Prettier bundle uses the Web `atob` decoder.
pub(crate) fn browser_binary(src: &JsString) -> Result<Vec<u8>, &'static str> {
    let units: Vec<_> = src
        .to_units()
        .into_iter()
        .filter(|unit| !matches!(unit, 9 | 10 | 12 | 13 | 32))
        .collect();
    let mut data = units.as_slice();
    if data.len().is_multiple_of(4) {
        data = data
            .strip_suffix(&[61, 61])
            .or_else(|| data.strip_suffix(&[61]))
            .unwrap_or(data);
    }
    if data.len() % 4 == 1 {
        return Err("The string to be decoded is not correctly encoded.");
    }
    if !data.iter().all(|&unit| {
        u8::try_from(unit)
            .is_ok_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'))
    }) {
        return Err("Invalid character");
    }
    Ok(binary(src))
}

fn digits(s: &[u8], at: usize, min: usize, max: usize) -> Option<usize> {
    let n = s[at..]
        .iter()
        .take(max)
        .take_while(|c| c.is_ascii_digit())
        .count();
    (n >= min).then_some(n)
}

/// `Number(str)` of an all-digit (optionally `digits.digits`) ASCII slice.
fn num(s: &str) -> f64 {
    s.parse::<f64>().unwrap_or(f64::NAN)
}

/// `parseSexagesimal(str, false)`
pub(crate) fn sexagesimal(s: &str) -> f64 {
    let (sign, body) = match s.as_bytes().first() {
        Some(b'-') => (-1.0, &s[1..]),
        Some(b'+') => (1.0, &s[1..]),
        _ => (1.0, s),
    };
    let res = body
        .replace('_', "")
        .split(':')
        .fold(0.0, |acc, p| acc * 60.0 + num(p));
    sign * res
}

/// `Date.UTC(y, m, d, h, mi, s, ms)` with every argument an integer: `NaN` when the result is out of the Date range.
fn date_utc(year: i64, month0: i64, day: i64, h: i64, mi: i64, s: i64, ms: i64) -> f64 {
    let year = if (0..=99).contains(&year) {
        1900 + year
    } else {
        year
    };
    let ym = year + month0.div_euclid(12);
    let mn = month0.rem_euclid(12);
    // days from civil (Howard Hinnant), month 1-based
    let (y, m) = if mn < 2 {
        (ym - 1, mn + 10)
    } else {
        (ym, mn - 2)
    };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * m + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468 + (day - 1);
    let t = days * 86_400_000 + h * 3_600_000 + mi * 60_000 + s * 1000 + ms;
    #[allow(clippy::cast_precision_loss)]
    let t = t as f64;
    if t.abs() > 8.64e15 { f64::NAN } else { t }
}

/// `timestamp.resolve(str)`: `Err` is the message of the Error it throws.
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn timestamp(s: &str) -> Result<f64, &'static str> {
    const NO_MATCH: &str = "!!timestamp expects a date, starting with yyyy-mm-dd";
    let b = s.as_bytes();
    let at = |i: usize| b.get(i).copied();
    // ^([0-9]{4})-([0-9]{1,2})-([0-9]{1,2})
    let mut i = 0;
    if digits(b, 0, 4, 4).is_none() {
        return Err(NO_MATCH);
    }
    let year = num(&s[0..4]);
    i += 4;
    if at(i) != Some(b'-') {
        return Err(NO_MATCH);
    }
    i += 1;
    let Some(n) = digits(b, i, 1, 2) else {
        return Err(NO_MATCH);
    };
    let month = num(&s[i..i + n]);
    i += n;
    if at(i) != Some(b'-') {
        return Err(NO_MATCH);
    }
    i += 1;
    let Some(n) = digits(b, i, 1, 2) else {
        return Err(NO_MATCH);
    };
    let day = num(&s[i..i + n]);
    i += n;
    let (mut hour, mut minute, mut second, mut millisec) = (0.0, 0.0, 0.0, 0.0);
    let mut tz: Option<&str> = None;
    if i < b.len() {
        // (?:t|T|[ \t]+)
        if matches!(at(i), Some(b't' | b'T')) {
            i += 1;
        } else if matches!(at(i), Some(b' ' | b'\t')) {
            while matches!(at(i), Some(b' ' | b'\t')) {
                i += 1;
            }
        } else {
            return Err(NO_MATCH);
        }
        let Some(n) = digits(b, i, 1, 2) else {
            return Err(NO_MATCH);
        };
        hour = num(&s[i..i + n]);
        i += n;
        if at(i) != Some(b':') {
            return Err(NO_MATCH);
        }
        i += 1;
        let Some(n) = digits(b, i, 1, 2) else {
            return Err(NO_MATCH);
        };
        minute = num(&s[i..i + n]);
        i += n;
        if at(i) != Some(b':') {
            return Err(NO_MATCH);
        }
        i += 1;
        let Some(n) = digits(b, i, 1, 2) else {
            return Err(NO_MATCH);
        };
        let sec_start = i;
        i += n;
        if at(i) == Some(b'.') {
            if let Some(f) = digits(b, i + 1, 1, usize::MAX) {
                let frac = &s[i..=i + f]; // ".ddd"
                millisec = num(&format!("{frac}00")[1..4]);
                i += 1 + f;
            }
        }
        second = num(&s[sec_start..i]);
        // (?:[ \t]*(Z|[-+][012]?[0-9](?::[0-9]{2})?))?$
        let mut j = i;
        while matches!(at(j), Some(b' ' | b'\t')) {
            j += 1;
        }
        let tz_end = match at(j) {
            Some(b'Z') => Some(j + 1),
            Some(b'-' | b'+') => {
                let mut k = j + 1;
                if matches!(at(k), Some(b'0'..=b'2')) && matches!(at(k + 1), Some(b'0'..=b'9')) {
                    k += 2;
                } else if matches!(at(k), Some(b'0'..=b'9')) {
                    k += 1;
                } else {
                    k = 0;
                }
                if k == 0 {
                    None
                } else {
                    if at(k) == Some(b':') && digits(b, k + 1, 2, 2).is_some() {
                        k += 3;
                    }
                    Some(k)
                }
            }
            _ => None,
        };
        match tz_end {
            Some(e) if e == b.len() => tz = Some(&s[j..e]),
            _ if i == b.len() => {}
            _ => return Err(NO_MATCH),
        }
    }
    let int = |v: f64| v as i64;
    let mut date = date_utc(
        int(year),
        int(month) - 1,
        int(day),
        int(hour),
        int(minute),
        int(second),
        int(millisec),
    );
    if let Some(tz) = tz.filter(|t| *t != "Z") {
        let mut d = sexagesimal(tz);
        if d.abs() < 30.0 {
            d *= 60.0;
        }
        date -= 60000.0 * d;
    }
    // new Date(date): TimeClip
    Ok(if date.is_nan() || date.abs() > 8.64e15 {
        f64::NAN
    } else {
        date + 0.0
    })
}

/// `resolvePairs(seq, onError)`: each item of the sequence becomes a pair.
pub(crate) fn resolve_pairs(node: &mut Node, on_error: &mut dyn FnMut(&str)) {
    match &mut node.kind {
        NodeKind::Seq(seq) => {
            let flow = seq.flow;
            let flow_token_state = seq.flow_token_state;
            let flow_end = seq.flow_end;
            let mut pairs = Vec::with_capacity(seq.items.len());
            for item in std::mem::take(&mut seq.items) {
                let Node {
                    range,
                    tag,
                    anchor,
                    comment,
                    comment_before,
                    space_before,
                    custom_tag_return_type,
                    kind,
                } = item;
                pairs.push(match kind {
                    NodeKind::Map(m) => {
                        if m.items.len() > 1 {
                            on_error(errors::PAIRS_OWN_INDICATOR);
                        }
                        let mut pair = m.items.into_iter().next().unwrap_or_else(|| Pair {
                            key: Node::new(
                                NodeRange::new(0, 0, 0),
                                NodeKind::Scalar(Scalar {
                                    value: ScalarValue::Null,
                                    style: None,
                                    source: None,
                                    src_token_kind: ScalarSrcKind::None,
                                    src_token_len: TextSize::new(0),
                                }),
                            ),
                            value: None,
                        });
                        if let Some(cb) = comment_before {
                            pair.key.comment_before = Some(match pair.key.comment_before.take() {
                                Some(k) => format!("{cb}\n{k}"),
                                None => cb,
                            });
                        }
                        if let Some(c) = comment {
                            let cn = match &mut pair.value {
                                Some(v) => v,
                                None => &mut pair.key,
                            };
                            cn.comment = Some(match cn.comment.take() {
                                Some(x) => format!("{c}\n{x}"),
                                None => c,
                            });
                        }
                        pair
                    }
                    kind => Pair {
                        key: Node {
                            range,
                            tag,
                            anchor,
                            comment,
                            comment_before,
                            space_before,
                            custom_tag_return_type,
                            kind,
                        },
                        value: None,
                    },
                });
            }
            node.kind = NodeKind::PairSeq(PairSeq {
                items: pairs,
                flow,
                flow_token_state,
                flow_end,
            });
        }
        NodeKind::PairSeq(_) => {}
        _ => on_error(errors::EXPECTED_SEQ_FOR_TAG),
    }
}

/// `omap.resolve(seq, onError)`
pub(crate) fn resolve_omap(node: &mut Node, on_error: &mut dyn FnMut(&str)) {
    resolve_pairs(node, on_error);
    if let NodeKind::PairSeq(ps) = &node.kind {
        let mut seen: Vec<&ScalarValue> = Vec::new();
        for p in &ps.items {
            if let Some(sc) = p.key.as_scalar() {
                // Array.prototype.includes: SameValueZero
                let dup = seen.iter().any(|v| match (v, &sc.value) {
                    (ScalarValue::Number(a), ScalarValue::Number(b)) => {
                        a == b || (a.is_nan() && b.is_nan())
                    }
                    (a, b) => a.js_strict_eq(b),
                });
                if dup {
                    on_error(&errors::omap_duplicate_key(
                        &sc.value.js_value().to_js_string(),
                    ));
                } else {
                    seen.push(&sc.value);
                }
            }
        }
    }
}

/// `set.resolve(map, onError)`: every item must be a key without a value (or with a bare null).
pub(crate) fn resolve_set(node: &Node, on_error: &mut dyn FnMut(&str)) {
    if let NodeKind::Map(m) = &node.kind {
        let all_null = m.items.iter().all(|p| match &p.value {
            None => true,
            Some(v) => {
                v.as_scalar()
                    .is_some_and(|s| matches!(s.value, ScalarValue::Null | ScalarValue::Undefined))
                    && v.comment_before.is_none()
                    && v.comment.is_none()
                    && v.tag.is_none()
            }
        });
        if !all_null {
            on_error(errors::SET_NULL_VALUES);
        }
    } else {
        on_error(errors::EXPECTED_MAP_FOR_TAG);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_follows_node() {
        // expected: node's Buffer.from(s, 'base64')
        for (s, hex) in [
            ("QUJD", "414243"),
            ("QUJD=REVG", "414243"),
            ("QU JD\nREVG", "414243444546"),
            ("Q", ""),
            ("QU", "41"),
            ("QUJ", "4142"),
            ("QU!JD", "414243"),
            ("QU-_JD", "414fbf24"),
            ("QUJDR", "414243"),
            ("=QUJD", ""),
            ("QUJD\u{1F600}REVG", "414243"),
            ("aaaaa", "69a69a"),
        ] {
            let got =
                binary(&JsString::Valid(s.to_owned()))
                    .iter()
                    .fold(String::new(), |mut a, b| {
                        let _ = std::fmt::Write::write_fmt(&mut a, format_args!("{b:02x}"));
                        a
                    });
            assert_eq!(got, hex, "{s:?}");
        }
    }

    #[test]
    fn timestamps_follow_date_utc() {
        assert_eq!(
            timestamp("2001-12-14").map(f64::to_bits),
            Ok(1_008_288_000_000.0f64.to_bits())
        );
        assert_eq!(
            timestamp("2001-12-14t21:59:43.10-05:00"),
            Ok(1_008_385_183_100.0)
        );
        assert_eq!(
            timestamp("2001-12-14 21:59:43.10 -5"),
            Ok(1_008_385_183_100.0)
        );
        assert_eq!(timestamp("2001-12-14 21:59:43 Z"), Ok(1_008_367_183_000.0));
        assert!(timestamp("0099-01-01").is_ok());
        assert!(timestamp("2001-12-14 21:59").is_err());
        assert!(timestamp("2001-1-1x").is_err());
        assert!(timestamp("12-12-12").is_err());
    }
}
