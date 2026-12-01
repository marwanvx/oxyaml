//! The tag lists. Port of eemeli/yaml 2.8.3 `src/schema/{Schema,tags}.js`, the core schema
//! (`schema/core/*.js`, `schema/common/*.js`) and yaml-language-server's `!include` tag
//! (`parser/custom-tag-provider.js`).
//!
//! A tag is data (name, collection kind, default flag) plus a [`Resolver`] that names the upstream
//! `test`/`resolve` pair; the regexes of `test` are hand-written matchers.

pub(crate) mod yaml11;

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
        )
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
            _ => return None,
        })
    }

    /// `tag.resolve(value, onError, options)` for a scalar. `on_error` is upstream's `onError(msg)` callback.
    /// §Err§ is the message of an Error the upstream resolver throws.
    pub(crate) fn resolve_scalar(
        &self,
        value: &JsString,
        on_error: &mut dyn FnMut(&str),
    ) -> Result<ScalarValue, String> {
        let s = value.to_lossy();
        let s: &str = &s;
        Ok(match self.resolver {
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
            Resolver::Include => {
                if !value.is_empty() && !trim(s).is_empty() {
                    value.clone().into()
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
            | Resolver::Set => value.clone().into(),
        })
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

/// A tag from yls's `yaml.customTags` setting (`CommonTagImpl`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CustomTag {
    pub tag: String,
    pub kind: CustomTagKind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CustomTagKind {
    Scalar,
    Mapping,
    Sequence,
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
        // The yaml-1.1 tag list is task 1.3; until then a 1.1 document resolves with the core tags.
        let mut tags = vec![
            Tag::core(
                "tag:yaml.org,2002:map",
                Some(CollectionKind::Map),
                Resolver::Map,
            ),
            Tag::core(
                "tag:yaml.org,2002:seq",
                Some(CollectionKind::Seq),
                Resolver::Seq,
            ),
            Tag::core("tag:yaml.org,2002:str", None, Resolver::Str),
            Tag::core("tag:yaml.org,2002:null", None, Resolver::Null),
            Tag::core("tag:yaml.org,2002:bool", None, Resolver::Bool),
            Tag::core("tag:yaml.org,2002:int", None, Resolver::IntOct),
            Tag::core("tag:yaml.org,2002:int", None, Resolver::Int),
            Tag::core("tag:yaml.org,2002:int", None, Resolver::IntHex),
            Tag::core("tag:yaml.org,2002:float", None, Resolver::FloatNaN),
            Tag::core("tag:yaml.org,2002:float", None, Resolver::FloatExp),
            Tag::core("tag:yaml.org,2002:float", None, Resolver::Float),
        ];
        for c in custom {
            let (collection, resolver) = match c.kind {
                CustomTagKind::Scalar => (None, Resolver::CustomScalar),
                CustomTagKind::Mapping => (Some(CollectionKind::Map), Resolver::CustomCollection),
                CustomTagKind::Sequence => (Some(CollectionKind::Seq), Resolver::CustomCollection),
            };
            tags.push(Tag {
                tag: Cow::Owned(c.tag.clone()),
                collection,
                default: TagDefault::No,
                resolver,
            });
        }
        tags.push(Tag {
            tag: Cow::Borrowed("!include"),
            collection: None,
            default: TagDefault::No,
            resolver: Resolver::Include,
        });
        // resolveKnownTags: true for YAML 1.2 (coreKnownTags), false for 1.1 (whose own list has them)
        let known_tags = if version == Version::V1_2 {
            let known = |tag: &'static str, collection, default, resolver| Tag {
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
