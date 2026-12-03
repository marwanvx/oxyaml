//! The token concatenation paths in eemeli/yaml `src/parse/cst-stringify.ts` reached by the action rewriters.

use std::collections::HashSet;

use oxyaml_syntax::{MAX_DEPTH, cst};

/// The optional change to the newline in the trailing tokens of a reordered value.
#[derive(Clone, Copy)]
pub(super) enum Newline<'tree, 'src> {
    Append(&'tree cst::Node<'src>),
    Remove(&'tree cst::Node<'src>, usize),
}

pub(super) struct Stringifier<'a> {
    pub(super) output: String,
    pub(super) stripped_starts: &'a mut HashSet<usize>,
}

impl Stringifier<'_> {
    /// `stringifyItem` in eemeli/yaml `src/parse/cst-stringify.ts`.
    pub(super) fn stringify_item<'src>(
        &mut self,
        start: &[cst::Tok<'_>],
        key: &cst::Key<'_>,
        sep: Option<&[cst::Tok<'_>]>,
        value: Option<&cst::Node<'src>>,
        newline: Option<Newline<'_, 'src>>,
        depth: usize,
    ) {
        for token in start {
            if !self.stripped_starts.contains(&token.offset) {
                self.output.push_str(token.source);
            }
        }
        if let cst::Key::Node(node) = key {
            self.stringify_token(node, None, depth);
        }
        for token in sep.into_iter().flatten() {
            self.output.push_str(token.source);
        }
        if let Some(node) = value {
            self.stringify_token(node, newline, depth);
        }
    }

    /// `stringifyToken` in eemeli/yaml `src/parse/cst-stringify.ts`.
    pub(super) fn stringify_token<'src>(
        &mut self,
        node: &cst::Node<'src>,
        newline: Option<Newline<'_, 'src>>,
        depth: usize,
    ) {
        if depth >= MAX_DEPTH {
            return;
        }
        let skip = match newline {
            Some(Newline::Remove(target, index)) if std::ptr::eq(target, node) => Some(index),
            _ => None,
        };
        let append = matches!(newline, Some(Newline::Append(target)) if std::ptr::eq(target, node));
        match node {
            cst::Node::BlockScalar(scalar) => {
                for (index, prop) in scalar.props.iter().enumerate() {
                    if Some(index) == skip {
                        continue;
                    }
                    match prop {
                        cst::Prop::Tok(token) => self.output.push_str(token.source),
                        cst::Prop::Node(node) => self.stringify_token(node, None, depth + 1),
                    }
                }
                if append {
                    self.output.push('\n');
                }
                self.output.push_str(scalar.source);
            }
            cst::Node::BlockMap(block) | cst::Node::BlockSeq(block) => {
                self.stringify_items(&block.items, newline, depth + 1);
            }
            cst::Node::Flow(flow) => {
                self.output.push_str(flow.start.source);
                self.stringify_items(&flow.items, newline, depth + 1);
                self.stringify_end(&flow.end, skip, append);
            }
            cst::Node::Scalar(scalar) => {
                self.output.push_str(scalar.source);
                self.stringify_end(scalar.end.as_deref().unwrap_or_default(), skip, append);
            }
            cst::Node::Source(token) => self.output.push_str(token.source),
            cst::Node::Error { source, .. } => self.output.push_str(source),
            _ => {}
        }
    }

    fn stringify_items<'src>(
        &mut self,
        items: &[cst::Item<'src>],
        newline: Option<Newline<'_, 'src>>,
        depth: usize,
    ) {
        for item in items {
            self.stringify_item(
                &item.start,
                &item.key,
                item.sep.as_deref(),
                item.value.as_deref(),
                newline,
                depth,
            );
        }
    }

    fn stringify_end(&mut self, end: &[cst::Tok<'_>], skip: Option<usize>, append: bool) {
        for (index, token) in end.iter().enumerate() {
            if Some(index) != skip {
                self.output.push_str(token.source);
            }
        }
        if append {
            self.output.push('\n');
        }
    }
}
