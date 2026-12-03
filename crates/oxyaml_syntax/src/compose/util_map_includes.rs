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
    String(String),
    LoneSurrogate(Vec<u16>),
}

impl CanonicalKey {
    fn from_node(node: &Node) -> Option<Self> {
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
    pub(crate) fn check_and_insert(&mut self, ctx: &Ctx, items: &[Pair], search: &Node) -> bool {
        if !ctx.options.unique_keys {
            return false;
        }
        if let Some(set) = &mut self.set {
            return CanonicalKey::from_node(search).is_some_and(|key| !set.insert(key));
        }
        if items.len() < HASH_THRESHOLD {
            return map_includes(items, search);
        }
        let mut set = HashSet::with_capacity(items.len() + 1);
        for pair in items {
            if let Some(key) = CanonicalKey::from_node(&pair.key) {
                set.insert(key);
            }
        }
        let duplicate = CanonicalKey::from_node(search).is_some_and(|key| !set.insert(key));
        self.set = Some(set);
        duplicate
    }
}

fn map_includes(items: &[Pair], search: &Node) -> bool {
    items
        .iter()
        .any(|p| match (p.key.as_scalar(), search.as_scalar()) {
            (Some(a), Some(b)) => a.value.js_strict_eq(&b.value),
            _ => false,
        })
}
