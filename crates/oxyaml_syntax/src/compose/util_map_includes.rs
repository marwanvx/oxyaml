//! Port of `compose/util-map-includes.js`.

use super::Ctx;
use crate::nodes::{Node, Pair};

/// `mapIncludes(ctx, items, search)` honors `uniqueKeys`: scalar keys are equal when their
/// resolved values are JS-strictly-equal (so `1`, `0x1` and `1.0` collide, `"1"` and `1` do not, `.nan` never does).
pub(crate) fn map_includes(ctx: &Ctx, items: &[Pair], search: &Node) -> bool {
    ctx.options.unique_keys
        && items
            .iter()
            .any(|p| match (p.key.as_scalar(), search.as_scalar()) {
                (Some(a), Some(b)) => a.value.js_strict_eq(&b.value),
                _ => false,
            })
}
