//! Port of `compose/util-map-includes.js`.

use std::collections::HashSet;

use super::Ctx;
use crate::nodes::{Node, Pair, ScalarValue};

const HASH_THRESHOLD: usize = 16;

/// Canonical scalar key matching [`ScalarValue::js_strict_eq`] semantics (`NaN`, `Binary`,
/// `Timestamp`, and `MergeKey` are omitted because they never compare strictly equal).
#[derive(Hash, PartialEq, Eq)]
enum CanonicalKey {
    Null,
    Undefined,
    Bool(bool),
    /// IEEE-754 bits with `-0.0` canonicalized to `+0.0`.
    Number(u64),
    /// An integer past 2^53, compared exactly (yls#1145).
    BigInt(i128),
    String(String),
    LoneSurrogate(Vec<u16>),
}

impl CanonicalKey {
    fn from_node(node: &Node, text: &str) -> Option<Self> {
        if let Some(n) = big_int(node, text) {
            return Some(Self::BigInt(n));
        }
        let scalar = node.as_scalar()?;
        Some(match &scalar.value {
            ScalarValue::Null => Self::Null,
            ScalarValue::Undefined => Self::Undefined,
            ScalarValue::Bool(b) => Self::Bool(*b),
            ScalarValue::Number(n) => {
                if n.is_nan() {
                    return None;
                }
                let bits = if *n == 0.0 {
                    0.0_f64.to_bits()
                } else {
                    n.to_bits()
                };
                Self::Number(bits)
            }
            ScalarValue::String(s) => Self::String(s.clone()),
            ScalarValue::LoneSurrogateString(u) => Self::LoneSurrogate(u.clone()),
            ScalarValue::Binary(_) | ScalarValue::Timestamp(_) | ScalarValue::MergeKey => {
                return None;
            }
        })
    }
}

/// Per-map set of canonical scalar keys when `unique_keys` is enabled.
#[derive(Default)]
pub(crate) struct MapKeySet {
    set: Option<HashSet<CanonicalKey>>,
}

impl MapKeySet {
    /// `mapIncludes(ctx, items, search)`, recording `search` for subsequent checks in the map.
    pub(crate) fn check_and_insert(
        &mut self,
        ctx: &Ctx,
        text: &str,
        items: &[Pair],
        search: &Node,
    ) -> bool {
        if !ctx.options.unique_keys {
            return false;
        }
        if let Some(set) = &mut self.set {
            return CanonicalKey::from_node(search, text).is_some_and(|key| !set.insert(key));
        }
        if items.len() < HASH_THRESHOLD {
            return map_includes(items, search, text);
        }
        let mut set = HashSet::with_capacity(items.len() + 1);
        for pair in items {
            if let Some(key) = CanonicalKey::from_node(&pair.key, text) {
                set.insert(key);
            }
        }
        let duplicate = CanonicalKey::from_node(search, text).is_some_and(|key| !set.insert(key));
        self.set = Some(set);
        duplicate
    }
}

fn map_includes(items: &[Pair], search: &Node, text: &str) -> bool {
    items
        .iter()
        .any(|p| match (p.key.as_scalar(), search.as_scalar()) {
            (Some(a), Some(b)) if a.value.js_strict_eq(&b.value) => {
                // Distinct integers past 2^53 round to the same f64 (yls#1145).
                match (big_int(&p.key, text), big_int(search, text)) {
                    (Some(x), Some(y)) => x == y,
                    _ => true,
                }
            }
            _ => false,
        })
}

/// The exact value of an integer key too large for an f64 to hold, read from its source.
fn big_int(node: &Node, text: &str) -> Option<i128> {
    let ScalarValue::Number(n) = node.as_scalar()?.value else {
        return None;
    };
    if n.abs() <= 9_007_199_254_740_991.0 {
        return None;
    }
    let src = text
        .get(node.range.start_usize()..node.range.value_end_usize())?
        .trim();
    let (neg, body) = match src.as_bytes().first()? {
        b'-' => (true, &src[1..]),
        b'+' => (false, &src[1..]),
        _ => (false, src),
    };
    let body = body.replace('_', "");
    let (radix, digits) = if let Some(d) = body.strip_prefix("0x") {
        (16, d)
    } else if let Some(d) = body.strip_prefix("0o") {
        (8, d)
    } else if let Some(d) = body.strip_prefix("0b") {
        (2, d)
    } else if body.len() > 1 && body.starts_with('0') {
        return None; // octal in YAML 1.1, decimal in 1.2: keep the f64 comparison
    } else {
        (10, body.as_str())
    };
    let v = i128::from_str_radix(digits, radix).ok()?;
    Some(if neg { -v } else { v })
}
