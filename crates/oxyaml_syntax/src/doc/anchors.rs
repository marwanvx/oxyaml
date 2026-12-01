//! Port of the parts of eemeli/yaml 2.8.3 `src/doc/anchors.js` that read a composed tree (`anchorIsValid`, `anchorNames`).

use crate::errors;
use crate::nodes::{Node, NodeKind};
use std::collections::BTreeSet;

/// `anchorIsValid(anchor)`: `Err` holds the message of the error upstream throws.
///
/// # Errors
/// The anchor has whitespace, a control character or a flow indicator.
pub fn anchor_is_valid(anchor: &str) -> Result<(), String> {
    // /[\x00-\x19\s,[\]{}]/ : note \x19, not \x1f
    let bad = anchor.chars().any(|c| {
        (c as u32) <= 0x19 || crate::js::is_js_space(c) || matches!(c, ',' | '[' | ']' | '{' | '}')
    });
    if bad {
        Err(errors::anchor_invalid(anchor))
    } else {
        Ok(())
    }
}

/// `anchorNames(root)`: the non-empty anchor names in the tree.
#[must_use]
pub fn anchor_names(root: &Node) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut work = vec![root];
    while let Some(n) = work.pop() {
        if let Some(a) = n.anchor.as_ref().filter(|a| !a.name.is_empty()) {
            names.insert(a.name.clone());
        }
        match &n.kind {
            NodeKind::Map(m) => {
                for p in &m.items {
                    work.push(&p.key);
                    work.extend(p.value.as_ref());
                }
            }
            NodeKind::Seq(s) => work.extend(&s.items),
            _ => {}
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchor_validity() {
        assert!(anchor_is_valid("a-b").is_ok());
        assert_eq!(
            anchor_is_valid("a b").unwrap_err(),
            "Anchor must not contain whitespace or control characters: \"a b\""
        );
        assert!(anchor_is_valid("a\u{1a}").is_ok());
        assert!(anchor_is_valid("a{").is_err());
    }
}
