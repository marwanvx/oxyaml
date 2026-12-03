use std::collections::{HashMap, HashSet};
use std::slice;

use oxyaml_syntax::MAX_DEPTH;

use super::PrintError;
use super::builders::{Align, Doc, GroupOptions, Node, join};

impl Node {
    /// Traversal order when following expanded states in Prettier's `document/utilities/traverse-doc.js`.
    pub(super) fn get_doc_parts(&self) -> &[Doc] {
        match self {
            Self::Array(parts) | Self::Fill(parts) => parts,
            Self::IfBreak { contents, .. } => contents,
            Self::Group { contents, options } => options
                .expanded_states
                .as_deref()
                .unwrap_or_else(|| slice::from_ref(contents)),
            Self::Align(_, contents)
            | Self::Indent(contents)
            | Self::IndentIfBreak { contents, .. }
            | Self::Label(_, contents)
            | Self::LineSuffix(contents) => slice::from_ref(contents),
            _ => &[],
        }
    }
}

/// `mapDoc` from Prettier's `document/utilities/index.js`.
fn map_doc(doc: &Doc, cb: impl Fn(Doc) -> Doc) -> Result<Doc, PrintError> {
    fn rec(
        doc: &Doc,
        cb: &impl Fn(Doc) -> Doc,
        mapped: &mut HashMap<*const Node, Doc>,
        remaining_depth: usize,
    ) -> Result<Doc, PrintError> {
        let remaining_depth = remaining_depth
            .checked_sub(1)
            .ok_or(PrintError::DepthLimit)?;
        let node = doc.node();
        let key = std::ptr::from_ref(node);
        if let Some(result) = mapped.get(&key) {
            return Ok(result.clone());
        }

        let mut rec = |child| rec(child, cb, mapped, remaining_depth);
        let result = cb(match node {
            Node::Array(parts) => Doc::array(parts.iter().map(&mut rec).collect::<Result<_, _>>()?),
            Node::Fill(parts) => Doc::new(Node::Fill(
                parts.iter().map(&mut rec).collect::<Result<_, _>>()?,
            )),
            Node::IfBreak {
                contents: [broken, flat],
                group_id,
            } => Doc::new(Node::IfBreak {
                contents: [rec(broken)?, rec(flat)?],
                group_id: *group_id,
            }),
            Node::Group { contents, options } => {
                let expanded_states = options
                    .expanded_states
                    .as_ref()
                    .map(|states| states.iter().map(&mut rec).collect::<Result<Vec<_>, _>>())
                    .transpose()?;
                let contents = if let Some(states) = &expanded_states {
                    states
                        .first()
                        .ok_or(PrintError::EmptyExpandedStates)?
                        .clone()
                } else {
                    rec(contents)?
                };
                Doc::new(Node::Group {
                    contents,
                    options: GroupOptions {
                        expanded_states,
                        ..*options
                    },
                })
            }
            Node::Align(align, contents) => {
                let align = match align {
                    Align::Width(width) => Align::Width(*width),
                    Align::Text(text) => Align::Text(text.clone()),
                    Align::Root => Align::Root,
                };
                Doc::new(Node::Align(align, rec(contents)?))
            }
            Node::Indent(contents) => Doc::new(Node::Indent(rec(contents)?)),
            Node::IndentIfBreak {
                contents,
                group_id,
                negate,
            } => Doc::new(Node::IndentIfBreak {
                contents: rec(contents)?,
                group_id: *group_id,
                negate: *negate,
            }),
            Node::Label(label, contents) => Doc::new(Node::Label(label.clone(), rec(contents)?)),
            Node::LineSuffix(contents) => Doc::new(Node::LineSuffix(rec(contents)?)),
            _ => doc.clone(),
        });
        mapped.insert(key, result.clone());
        Ok(result)
    }

    if matches!(doc.node(), Node::String(_)) {
        return Ok(cb(doc.clone()));
    }
    if doc.depth() > MAX_DEPTH {
        return Err(PrintError::DepthLimit);
    }
    rec(doc, &cb, &mut HashMap::new(), MAX_DEPTH)
}

/// `breakParentGroup` from Prettier's `document/utilities/index.js`.
fn break_parent_group(group_stack: &[&Node], broken: &mut HashSet<*const Node>) {
    if let Some(node @ Node::Group { options, .. }) = group_stack.last().copied()
        && options.expanded_states.is_none()
        && !options.should_break
    {
        broken.insert(std::ptr::from_ref(node));
    }
}

/// `propagateBreaks` from Prettier's `document/utilities/index.js`.
pub(super) fn propagate_breaks(doc: &Doc) -> HashSet<*const Node> {
    enum Visit<'a> {
        Enter(&'a Doc),
        ExitGroup,
    }

    let mut broken = HashSet::new();
    let mut already_visited = HashSet::new();
    let mut group_stack: Vec<&Node> = Vec::new();
    let mut stack = vec![Visit::Enter(doc)];

    while let Some(visit) = stack.pop() {
        let node = match visit {
            Visit::Enter(doc) => doc.node(),
            Visit::ExitGroup => {
                if let Some(group @ Node::Group { options, .. }) = group_stack.pop()
                    && (options.should_break || broken.contains(&std::ptr::from_ref(group)))
                {
                    break_parent_group(&group_stack, &mut broken);
                }
                continue;
            }
        };
        match node {
            Node::BreakParent => break_parent_group(&group_stack, &mut broken),
            Node::Group { .. } => {
                group_stack.push(node);
                stack.push(Visit::ExitGroup);
                if !already_visited.insert(std::ptr::from_ref(node)) {
                    continue;
                }
            }
            _ => {}
        }
        stack.extend(node.get_doc_parts().iter().rev().map(Visit::Enter));
    }
    broken
}

/// `replaceEndOfLine` from Prettier's `document/utilities/index.js`.
///
/// # Errors
///
/// Returns an error for excessive nesting or an empty conditional group.
pub fn replace_end_of_line(doc: &Doc, replacement: &Doc) -> Result<Doc, PrintError> {
    map_doc(doc, |current| match current.node() {
        Node::String(text) => join(replacement, text.split('\n').map(Doc::from)),
        _ => current,
    })
}
