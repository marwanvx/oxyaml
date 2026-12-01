//! The tag lists. Port of eemeli/yaml 2.8.3 `src/schema/{Schema,tags}.js`, the core and yaml-1.1 schemas
//! (`schema/core/*.js`, `schema/yaml-1.1/*.js`, `schema/common/*.js`) and yaml-language-server's `!include` tag
//! (`parser/custom-tag-provider.js`).
//!
//! A tag is data (name, collection kind, default flag) plus a [`Resolver`] that names the upstream
//! `test`/`resolve` pair; the regexes of `test` are hand-written matchers.

mod custom_tags;
pub(crate) mod yaml11;

pub use custom_tags::{CustomReturnType, CustomTag, CustomTagKind};

use crate::doc::Version;
use crate::errors;
use crate::js::{JsString, parse_int_digits, trim};
use crate::nodes::ScalarValue;
use std::borrow::Cow;

/// `tag.collection`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CollectionKind {
    Map,
    Seq,
}

impl CollectionKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            CollectionKind::Map => "map",
            CollectionKind::Seq => "seq",
        }
    }
}

/// `tag.default`: `true`, `false` or `'key'`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TagDefault {
    No,
    Yes,
    /// Only used as a default for keys.
    Key,
}

/// The upstream `test` and `resolve` of a tag.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Resolver {
    /// `common/map.js`, `common/seq.js` (no scalar form).
    Map,
    Seq,
    /// `common/string.js`
    Str,
    /// `common/null.js`
    Null,
    /// `core/bool.js`
    Bool,
    /// `core/int.js`: `0o17`, `-12`, `0xFF`.
    IntOct,
    Int,
    IntHex,
    /// `core/float.js`: `.inf`/`.nan`, `1e3`, `1.5`.
    FloatNaN,
    FloatExp,
    Float,
    /// `yaml-1.1/bool.js`: `trueTag` and `falseTag` (`y`, `Yes`, `on`, ...).
    Bool11True,
    Bool11False,
    /// `yaml-1.1/int.js`: `0b101`, `010`, `1_000`, `0xFF` (underscores allowed).
    Int11Bin,
    Int11Oct,
    Int11,
    Int11Hex,
    /// `yaml-1.1/float.js` (`floatNaN` is the core one): `1_0e3`, `1_0.5`.
    Float11Exp,
    Float11,
    /// `yaml-1.1/timestamp.js`: sexagesimal `1:20` and `1:20.5`.
    IntTime,
    FloatTime,
    /// yls `IncludeTag`: a non-blank string, else the error `!include without value`.
    Include,
    /// `yaml-1.1/binary.js`, `merge.js`, `timestamp.js`: scalar tags a YAML 1.2 document knows by name.
    Binary,
    Merge,
    Timestamp,
    /// `yaml-1.1/omap.js`, `pairs.js`, `set.js`: collection tags a YAML 1.2 document knows by name.
    Omap,
    Pairs,
    Set,
    /// yls `CommonTagImpl` with type `scalar`: resolves to the string itself.
    CustomScalar,
    /// yls `CommonTagImpl` with type `mapping` or `sequence`: resolves to the collection itself.
    CustomCollection,
}

#[derive(Clone, Debug)]
pub struct Tag {
    /// The `returnType` of a yls custom tag, copied to `Node::custom_tag_return_type` of the nodes it resolves.
    pub return_type: Option<CustomReturnType>,
    pub tag: Cow<'static, str>,
    pub collection: Option<CollectionKind>,
    pub default: TagDefault,
    pub resolver: Resolver,
}

impl Tag {
    const fn core(
        tag: &'static str,
        collection: Option<CollectionKind>,
        resolver: Resolver,
    ) -> Self {
        Tag {
            return_type: None,
            tag: Cow::Borrowed(tag),
            collection,
            default: TagDefault::Yes,
            resolver,
        }
    }

    /// Whether upstream's tag object has a `test` regex.
    #[must_use]
    pub fn has_test(&self) -> bool {
        matches!(
            self.resolver,
            Resolver::Null
                | Resolver::Bool
                | Resolver::IntOct
                | Resolver::Int
                | Resolver::IntHex
                | Resolver::FloatNaN
                | Resolver::FloatExp
                | Resolver::Float
                | Resolver::Bool11True
                | Resolver::Bool11False
                | Resolver::Int11Bin
                | Resolver::Int11Oct
                | Resolver::Int11
                | Resolver::Int11Hex
                | Resolver::Float11Exp
                | Resolver::Float11
                | Resolver::IntTime
                | Resolver::FloatTime
                | Resolver::Merge
                | Resolver::Timestamp
        )
    }

    /// A cheap necessary condition for `test` to succeed, from the first byte of the value (`None`: empty value):
    /// the regexes of the number, bool and null tags all start with a fixed set of characters. `true` when unsure.
    #[must_use]
    pub fn first_byte_may_match(&self, first: Option<u8>) -> bool {
        let numeric = |b: Option<u8>| matches!(b, Some(b'0'..=b'9' | b'+' | b'-' | b'.'));
        match self.resolver {
            Resolver::Null => matches!(first, None | Some(b'~' | b'n' | b'N')),
            Resolver::Bool => matches!(first, Some(b't' | b'T' | b'f' | b'F')),
            Resolver::Bool11True | Resolver::Bool11False => matches!(
                first,
                Some(b'y' | b'Y' | b'n' | b'N' | b't' | b'T' | b'f' | b'F' | b'o' | b'O')
            ),
            Resolver::IntOct
            | Resolver::Int
            | Resolver::IntHex
            | Resolver::FloatNaN
            | Resolver::FloatExp
            | Resolver::Float
            | Resolver::Int11Bin
            | Resolver::Int11Oct
            | Resolver::Int11
            | Resolver::Int11Hex
            | Resolver::Float11
            | Resolver::IntTime
            | Resolver::FloatTime => numeric(first),
            // `1.1e3` and `e5` alike: the integer and fraction parts are optional.
            Resolver::Float11Exp => true,
            _ => true,
        }
    }

    /// `tag.test.test(value)`; `None` when the tag has no `test`.
    #[must_use]
    pub fn test(&self, s: &str) -> Option<bool> {
        Some(match self.resolver {
            Resolver::Null => matches!(s, "" | "~" | "null" | "Null" | "NULL"),
            Resolver::Bool => matches!(s, "true" | "True" | "TRUE" | "false" | "False" | "FALSE"),
            Resolver::IntOct => s
                .strip_prefix("0o")
                .is_some_and(|d| !d.is_empty() && d.bytes().all(|c| (b'0'..=b'7').contains(&c))),
            Resolver::Int => {
                let d = s.strip_prefix(['-', '+']).unwrap_or(s);
                !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit())
            }
            Resolver::IntHex => s
                .strip_prefix("0x")
                .is_some_and(|d| !d.is_empty() && d.bytes().all(|c| c.is_ascii_hexdigit())),
            Resolver::FloatNaN => {
                matches!(s, ".nan" | ".NaN" | ".NAN")
                    || matches!(
                        s.strip_prefix(['-', '+']).unwrap_or(s),
                        ".inf" | ".Inf" | ".INF"
                    )
            }
            Resolver::FloatExp => float_like(s, true),
            Resolver::Float => float_like(s, false),
            Resolver::Bool11True => matches!(
                s,
                "Y" | "y" | "yes" | "Yes" | "YES" | "true" | "True" | "TRUE" | "on" | "On" | "ON"
            ),
            Resolver::Bool11False => matches!(
                s,
                "N" | "n"
                    | "no"
                    | "No"
                    | "NO"
                    | "false"
                    | "False"
                    | "FALSE"
                    | "off"
                    | "Off"
                    | "OFF"
            ),
            Resolver::Int11Bin => radix_digits(s, "0b", |c| matches!(c, b'0' | b'1' | b'_')),
            Resolver::Int11Oct => radix_digits(s, "0", |c| matches!(c, b'0'..=b'7' | b'_')),
            Resolver::Int11Hex => radix_digits(s, "0x", |c| c.is_ascii_hexdigit() || c == b'_'),
            Resolver::Int11 => {
                let d = s.strip_prefix(['-', '+']).unwrap_or(s).as_bytes();
                d.first().is_some_and(u8::is_ascii_digit)
                    && d.iter().all(|c| c.is_ascii_digit() || *c == b'_')
            }
            Resolver::Float11 | Resolver::Float11Exp => {
                float11_like(s, self.resolver == Resolver::Float11Exp)
            }
            Resolver::IntTime => time_rest(s).is_some_and(str::is_empty),
            Resolver::FloatTime => time_rest(s)
                .and_then(|r| r.strip_prefix('.'))
                .is_some_and(|f| f.bytes().all(|c| c.is_ascii_digit() || c == b'_')),
            Resolver::Merge => s == "<<",
            Resolver::Timestamp => yaml11::timestamp(s).is_ok(),
            _ => return None,
        })
    }

    /// `tag.resolve(value, onError, options)` for a scalar. `on_error` is upstream's `onError(msg)` callback.
    /// §Err§ is the message of an Error the upstream resolver throws.
    /// `Ok(None)` means "the string itself", so the caller moves it instead of copying it.
    pub(crate) fn resolve_scalar(
        &self,
        value: &JsString,
        on_error: &mut dyn FnMut(&str),
    ) -> Result<Option<ScalarValue>, String> {
        let s = value.to_lossy();
        let s: &str = &s;
        Ok(Some(match self.resolver {
            Resolver::Binary => ScalarValue::Binary(yaml11::binary(value)),
            Resolver::Merge => ScalarValue::MergeKey,
            Resolver::Timestamp => {
                ScalarValue::Timestamp(yaml11::timestamp(s).map_err(str::to_owned)?)
            }
            Resolver::Null => ScalarValue::Null,
            Resolver::Bool => ScalarValue::Bool(matches!(s.as_bytes().first(), Some(b't' | b'T'))),
            Resolver::IntOct => ScalarValue::Number(parse_int_digits(&s[2..], 8, false)),
            Resolver::IntHex => ScalarValue::Number(parse_int_digits(&s[2..], 16, false)),
            Resolver::Int => {
                let (neg, d) = match s.as_bytes().first() {
                    Some(b'-') => (true, &s[1..]),
                    Some(b'+') => (false, &s[1..]),
                    _ => (false, s),
                };
                ScalarValue::Number(parse_int_digits(d, 10, neg))
            }
            Resolver::FloatNaN => {
                let n = s.len();
                if s.get(n.saturating_sub(3)..)
                    .is_some_and(|t| t.eq_ignore_ascii_case("nan"))
                {
                    ScalarValue::Number(f64::NAN)
                } else if s.starts_with('-') {
                    ScalarValue::Number(f64::NEG_INFINITY)
                } else {
                    ScalarValue::Number(f64::INFINITY)
                }
            }
            Resolver::FloatExp | Resolver::Float => {
                ScalarValue::Number(s.parse::<f64>().unwrap_or(f64::NAN))
            }
            Resolver::Bool11True => ScalarValue::Bool(true),
            Resolver::Bool11False => ScalarValue::Bool(false),
            Resolver::Int11Bin => ScalarValue::Number(int11(s, 2, 2)),
            Resolver::Int11Oct => ScalarValue::Number(int11(s, 1, 8)),
            Resolver::Int11 => ScalarValue::Number(int11(s, 0, 10)),
            Resolver::Int11Hex => ScalarValue::Number(int11(s, 2, 16)),
            Resolver::Float11Exp | Resolver::Float11 => {
                ScalarValue::Number(s.replace('_', "").parse::<f64>().unwrap_or(f64::NAN))
            }
            Resolver::IntTime | Resolver::FloatTime => ScalarValue::Number(yaml11::sexagesimal(s)),
            Resolver::Include => {
                if !value.is_empty() && !trim(s).is_empty() {
                    return Ok(None);
                } else {
                    on_error(errors::INCLUDE_WITHOUT_VALUE);
                    ScalarValue::Undefined
                }
            }
            Resolver::Str
            | Resolver::CustomScalar
            | Resolver::Map
            | Resolver::Seq
            | Resolver::CustomCollection
            | Resolver::Omap
            | Resolver::Pairs
            | Resolver::Set => return Ok(None),
        }))
    }
}

/// The regexes `^[-+]?(?:\.[0-9]+|[0-9]+\.[0-9]*)$` (`exp` false) and
/// `^[-+]?(?:\.[0-9]+|[0-9]+(?:\.[0-9]*)?)[eE][-+]?[0-9]+$` (`exp` true).
fn float_like(s: &str, exp: bool) -> bool {
    let s = s.strip_prefix(['-', '+']).unwrap_or(s);
    let digits = |t: &str| t.bytes().take_while(u8::is_ascii_digit).count();
    let int = digits(s);
    let after = &s[int..];
    let rest = if let Some(frac) = after.strip_prefix('.') {
        let f = digits(frac);
        if int == 0 && f == 0 {
            return false;
        }
        &frac[f..]
    } else if exp && int > 0 {
        after
    } else {
        return false;
    };
    if !exp {
        return rest.is_empty();
    }
    let Some(e) = rest.strip_prefix(['e', 'E']) else {
        return false;
    };
    let e = e.strip_prefix(['-', '+']).unwrap_or(e);
    !e.is_empty() && e.bytes().all(|c| c.is_ascii_digit())
}

/// `intResolve(str, offset, radix, opt)` of yaml-1.1/int.js: skip the sign and `offset` characters, drop `_`, `parseInt`.
fn int11(s: &str, offset: usize, radix: u32) -> f64 {
    let (neg, body) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let digits = body[offset..].replace('_', "");
    if digits.is_empty() {
        f64::NAN // parseInt('')
    } else {
        parse_int_digits(&digits, radix, neg)
    }
}

/// `^[-+]?<prefix>[<digits>_]+$`
fn radix_digits(s: &str, prefix: &str, ok: fn(u8) -> bool) -> bool {
    s.strip_prefix(['-', '+'])
        .unwrap_or(s)
        .strip_prefix(prefix)
        .is_some_and(|d| !d.is_empty() && d.bytes().all(ok))
}

/// The regexes `^[-+]?(?:[0-9][0-9_]*)?\.[0-9_]*$` (`exp` false) and
/// `^[-+]?(?:[0-9][0-9_]*)?(?:\.[0-9_]*)?[eE][-+]?[0-9]+$` (`exp` true).
fn float11_like(s: &str, exp: bool) -> bool {
    let s = s.strip_prefix(['-', '+']).unwrap_or(s);
    let us = |c: &u8| c.is_ascii_digit() || *c == b'_';
    let int = if s.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        s.bytes().take_while(us).count()
    } else {
        0
    };
    let rest = &s[int..];
    let frac = rest
        .strip_prefix('.')
        .map(|f| (f, f.bytes().take_while(us).count()));
    if !exp {
        return frac.is_some_and(|(f, n)| n == f.len());
    }
    let rest = frac.map_or(rest, |(f, n)| &f[n..]);
    rest.strip_prefix(['e', 'E']).is_some_and(|e| {
        let e = e.strip_prefix(['-', '+']).unwrap_or(e);
        !e.is_empty() && e.bytes().all(|c| c.is_ascii_digit())
    })
}

/// `^[-+]?[0-9][0-9_]*(?::[0-5]?[0-9])+` of the sexagesimal tags: what follows the last `:dd` group.
fn time_rest(s: &str) -> Option<&str> {
    let s = s.strip_prefix(['-', '+']).unwrap_or(s);
    if !s.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let mut rest = &s[s
        .bytes()
        .take_while(|c| c.is_ascii_digit() || *c == b'_')
        .count()..];
    let mut groups = 0;
    while let Some(r) = rest.strip_prefix(':') {
        let n = r.bytes().take_while(u8::is_ascii_digit).count();
        if n == 0 || n > 2 || (n == 2 && r.as_bytes()[0] > b'5') {
            return None;
        }
        rest = &r[n..];
        groups += 1;
    }
    (groups > 0).then_some(rest)
}

/// `schema/core/schema.js`
fn core_tags() -> Vec<Tag> {
    const MAP: Option<CollectionKind> = Some(CollectionKind::Map);
    const SEQ: Option<CollectionKind> = Some(CollectionKind::Seq);
    vec![
        Tag::core("tag:yaml.org,2002:map", MAP, Resolver::Map),
        Tag::core("tag:yaml.org,2002:seq", SEQ, Resolver::Seq),
        Tag::core("tag:yaml.org,2002:str", None, Resolver::Str),
        Tag::core("tag:yaml.org,2002:null", None, Resolver::Null),
        Tag::core("tag:yaml.org,2002:bool", None, Resolver::Bool),
        Tag::core("tag:yaml.org,2002:int", None, Resolver::IntOct),
        Tag::core("tag:yaml.org,2002:int", None, Resolver::Int),
        Tag::core("tag:yaml.org,2002:int", None, Resolver::IntHex),
        Tag::core("tag:yaml.org,2002:float", None, Resolver::FloatNaN),
        Tag::core("tag:yaml.org,2002:float", None, Resolver::FloatExp),
        Tag::core("tag:yaml.org,2002:float", None, Resolver::Float),
    ]
}

/// `schema/yaml-1.1/schema.js`, in upstream's order (the order decides which test wins).
fn yaml11_tags() -> Vec<Tag> {
    const MAP: Option<CollectionKind> = Some(CollectionKind::Map);
    const SEQ: Option<CollectionKind> = Some(CollectionKind::Seq);
    let with = |tag: &'static str, collection, default, resolver| Tag {
        default,
        ..Tag::core(tag, collection, resolver)
    };
    let (no, key) = (TagDefault::No, TagDefault::Key);
    vec![
        Tag::core("tag:yaml.org,2002:map", MAP, Resolver::Map),
        Tag::core("tag:yaml.org,2002:seq", SEQ, Resolver::Seq),
        Tag::core("tag:yaml.org,2002:str", None, Resolver::Str),
        Tag::core("tag:yaml.org,2002:null", None, Resolver::Null),
        Tag::core("tag:yaml.org,2002:bool", None, Resolver::Bool11True),
        Tag::core("tag:yaml.org,2002:bool", None, Resolver::Bool11False),
        Tag::core("tag:yaml.org,2002:int", None, Resolver::Int11Bin),
        Tag::core("tag:yaml.org,2002:int", None, Resolver::Int11Oct),
        Tag::core("tag:yaml.org,2002:int", None, Resolver::Int11),
        Tag::core("tag:yaml.org,2002:int", None, Resolver::Int11Hex),
        Tag::core("tag:yaml.org,2002:float", None, Resolver::FloatNaN),
        Tag::core("tag:yaml.org,2002:float", None, Resolver::Float11Exp),
        Tag::core("tag:yaml.org,2002:float", None, Resolver::Float11),
        with("tag:yaml.org,2002:binary", None, no, Resolver::Binary),
        with("tag:yaml.org,2002:merge", None, key, Resolver::Merge),
        with("tag:yaml.org,2002:omap", SEQ, no, Resolver::Omap),
        with("tag:yaml.org,2002:pairs", SEQ, no, Resolver::Pairs),
        with("tag:yaml.org,2002:set", MAP, no, Resolver::Set),
        Tag::core("tag:yaml.org,2002:int", None, Resolver::IntTime),
        Tag::core("tag:yaml.org,2002:float", None, Resolver::FloatTime),
        Tag::core("tag:yaml.org,2002:timestamp", None, Resolver::Timestamp),
    ]
}

/// `Schema` of Schema.js: the tags a document resolves with (`this.tags`), `knownTags` and `compat`.
#[derive(Clone, Debug)]
pub struct Schema {
    pub tags: Vec<Tag>,
    pub known_tags: Vec<Tag>,
    pub compat: Option<Vec<Tag>>,
}

impl Schema {
    /// `new Schema({ schema, resolveKnownTags, customTags })` the way Document.setSchema calls it, with yls's
    /// `customTags` array: the schema's tags, then `custom`, then yls's `!include` (`getCustomTags`).
    #[must_use]
    pub fn new(version: Version, custom: &[CustomTag]) -> Self {
        let mut tags = if version == Version::V1_1 {
            yaml11_tags()
        } else {
            core_tags()
        };
        for c in custom {
            let (collection, resolver) = match c.kind {
                CustomTagKind::Scalar => (None, Resolver::CustomScalar),
                CustomTagKind::Mapping => (Some(CollectionKind::Map), Resolver::CustomCollection),
                CustomTagKind::Sequence => (Some(CollectionKind::Seq), Resolver::CustomCollection),
            };
            tags.push(Tag {
                return_type: c.return_type,
                tag: Cow::Owned(c.tag.clone()),
                collection,
                default: TagDefault::No,
                resolver,
            });
        }
        tags.push(Tag {
            return_type: None,
            tag: Cow::Borrowed("!include"),
            collection: None,
            default: TagDefault::No,
            resolver: Resolver::Include,
        });
        // resolveKnownTags: true for YAML 1.2 (coreKnownTags), false for 1.1 (whose own list has them)
        let known_tags = if version == Version::V1_2 {
            let known = |tag: &'static str, collection, default, resolver| Tag {
                return_type: None,
                tag: Cow::Borrowed(tag),
                collection,
                default,
                resolver,
            };
            vec![
                known(
                    "tag:yaml.org,2002:binary",
                    None,
                    TagDefault::No,
                    Resolver::Binary,
                ),
                known(
                    "tag:yaml.org,2002:merge",
                    None,
                    TagDefault::Key,
                    Resolver::Merge,
                ),
                known(
                    "tag:yaml.org,2002:omap",
                    Some(CollectionKind::Seq),
                    TagDefault::No,
                    Resolver::Omap,
                ),
                known(
                    "tag:yaml.org,2002:pairs",
                    Some(CollectionKind::Seq),
                    TagDefault::No,
                    Resolver::Pairs,
                ),
                known(
                    "tag:yaml.org,2002:set",
                    Some(CollectionKind::Map),
                    TagDefault::No,
                    Resolver::Set,
                ),
                known(
                    "tag:yaml.org,2002:timestamp",
                    None,
                    TagDefault::Yes,
                    Resolver::Timestamp,
                ),
            ]
        } else {
            Vec::new()
        };
        Schema {
            tags,
            known_tags,
            compat: None,
        }
    }

    /// `schema[SCALAR]`: the string tag, the fallback of every scalar.
    pub(crate) fn scalar_tag() -> Tag {
        Tag::core("tag:yaml.org,2002:str", None, Resolver::Str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(r: Resolver, s: &str) -> bool {
        Tag::core("x", None, r).test(s).unwrap_or(false)
    }

    #[test]
    fn core_matchers_follow_the_regexes() {
        assert!(
            t(Resolver::Float, ".5") && t(Resolver::Float, "-1.") && t(Resolver::Float, "+0.50")
        );
        assert!(
            !t(Resolver::Float, ".") && !t(Resolver::Float, "1") && !t(Resolver::Float, ".5e1")
        );
        assert!(
            t(Resolver::FloatExp, "1e3")
                && t(Resolver::FloatExp, ".5E-3")
                && t(Resolver::FloatExp, "1.e+2")
        );
        assert!(
            !t(Resolver::FloatExp, "e3")
                && !t(Resolver::FloatExp, "1e")
                && !t(Resolver::FloatExp, ".e3")
        );
        assert!(
            t(Resolver::FloatNaN, "-.inf")
                && t(Resolver::FloatNaN, ".NaN")
                && !t(Resolver::FloatNaN, "-.nan")
        );
        assert!(
            t(Resolver::Int, "-0")
                && !t(Resolver::Int, "-")
                && t(Resolver::IntHex, "0xFf")
                && !t(Resolver::IntOct, "0o8")
        );
        assert!(t(Resolver::Null, "") && t(Resolver::Null, "~") && !t(Resolver::Null, "nULL"));
        assert!(t(Resolver::Bool, "True") && !t(Resolver::Bool, "tRUE"));
    }
}
