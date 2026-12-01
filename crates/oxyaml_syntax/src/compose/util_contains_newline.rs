//! Port of `compose/util-contains-newline.js`.

use crate::cst::{Node, Ty};

/// `containsNewline(key)` (`null` for no key counts as false).
pub(crate) fn contains_newline(key: Option<&Node<'_>>) -> bool {
    let Some(key) = key else { return false };
    match key {
        Node::Scalar(s)
            if matches!(
                s.ty,
                Ty::Alias | Ty::Scalar | Ty::DoubleQuotedScalar | Ty::SingleQuotedScalar
            ) =>
        {
            s.source.contains('\n')
                || s.end
                    .as_ref()
                    .is_some_and(|e| e.iter().any(|t| t.ty == Ty::Newline))
        }
        Node::Flow(f) => f.items.iter().any(|it| {
            it.start.iter().any(|t| t.ty == Ty::Newline)
                || it
                    .sep
                    .as_ref()
                    .is_some_and(|s| s.iter().any(|t| t.ty == Ty::Newline))
                || contains_newline(super::key_node(it))
                || contains_newline(it.value.as_deref())
        }),
        _ => true,
    }
}
