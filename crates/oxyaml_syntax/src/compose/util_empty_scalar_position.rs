//! Port of `compose/util-empty-scalar-position.js`.

use crate::cst::{Tok, Ty};

/// `emptyScalarPosition(offset, before, pos)`
pub(crate) fn empty_scalar_position(
    mut offset: usize,
    before: Option<&[Tok<'_>]>,
    pos: Option<usize>,
) -> usize {
    if let Some(before) = before {
        let pos = pos.unwrap_or(before.len());
        let mut i = pos;
        while i > 0 {
            i -= 1;
            let st = &before[i];
            if matches!(st.ty, Ty::Space | Ty::Comment | Ty::Newline) {
                offset = offset.saturating_sub(st.source.len());
                continue;
            }
            // Technically, an empty scalar is immediately after the last non-empty node, but it's more useful
            // to place it after any whitespace.
            i += 1;
            while let Some(st) = before.get(i) {
                if st.ty != Ty::Space {
                    break;
                }
                offset += st.source.len();
                i += 1;
            }
            break;
        }
    }
    offset
}
