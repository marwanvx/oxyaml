//! yls `utils/flow-style-rewriter.ts`.

use std::collections::HashSet;

use oxyaml_syntax::cst;

use super::cst_stringify::Stringifier;
use super::{NO_OFFSET, NO_ROOT_PARENT, NO_TYPE};

pub(super) struct FlowStyleRewriter<'a> {
    pub(super) indentation: &'a str,
}

impl FlowStyleRewriter<'_> {
    /// `FlowStyleRewriter.write` in yls `utils/flow-style-rewriter.ts`.
    pub(super) fn write(
        &self,
        node: &cst::Node<'_>,
        parent_type: Option<&str>,
        stripped_starts: &mut HashSet<usize>,
    ) -> Result<Option<String>, &'static str> {
        let cst::Node::Flow(collection) = node else {
            return Ok(None);
        };
        let block_map = collection.start.ty == cst::Ty::FlowMapStart;
        let parent_type = parent_type.ok_or(NO_ROOT_PARENT)?;

        let mut writer = Stringifier {
            output: String::new(),
            stripped_starts,
        };
        // CST.visit enters the item, then visits the key collection before the value collection.
        let mut work: Vec<_> = collection.items.iter().rev().collect();
        while let Some(item) = work.pop() {
            if block_map {
                if !matches!(item.key, cst::Key::Node(_)) {
                    return Err(if matches!(item.key, cst::Key::Null) {
                        "Cannot read properties of null (reading 'offset')"
                    } else {
                        NO_OFFSET
                    });
                }
                if parent_type == "property" {
                    writer.output.push('\n');
                }
                writer.output.push_str(self.indentation);
                writer.stringify_item(
                    &[],
                    &item.key,
                    item.sep.as_deref(),
                    item.value.as_deref(),
                    None,
                    0,
                );
            } else {
                let value = item.value.as_deref().ok_or(NO_OFFSET)?;
                writer.output.push('\n');
                writer.output.push_str(self.indentation);
                writer.output.push_str("- ");
                writer.stringify_token(value, None, 0);
            }
            let value = item.value.as_deref().ok_or(NO_TYPE)?;
            if matches!(value, cst::Node::Flow(_)) {
                continue;
            }

            for node in [
                Some(value),
                match &item.key {
                    cst::Key::Node(key) => Some(&**key),
                    _ => None,
                },
            ]
            .into_iter()
            .flatten()
            {
                let items = match node {
                    cst::Node::BlockMap(block) | cst::Node::BlockSeq(block) => &block.items,
                    cst::Node::Flow(flow) => &flow.items,
                    _ => continue,
                };
                work.extend(items.iter().rev());
            }
        }
        Ok(Some(writer.output))
    }
}
