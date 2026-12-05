//! Port of eemeli/yaml v2.8.3 src/parse/parser.ts (CST parser) and line-counter.ts.
//!
//! Ownership model: the JS parser shares nothing by reference except arrays it deliberately aliases and
//! then mutates (`getPrevProps` + `getFirstKeyStartProps` splice a parent's trailing props out). Here the stack
//! owns its nodes; `pop` moves a finished node into its parent; the aliasing cases become
//! `&mut Vec<Tok>` helpers. Offsets are UTF-8 byte offsets (see lexer.rs).

use super::lexer::Lexer;
use super::tokens::*;
use crate::errors;
use bumpalo::Bump;

fn pair_separator<'a>(token: Tok<'a>, bump: &'a Bump) -> BVec<'a, Tok<'a>> {
    // The value indicator is usually followed by whitespace.
    let mut sep = BVec::with_capacity_in(2, bump);
    sep.push(token);
    sep
}

fn find_non_empty_index(list: &[Tok<'_>]) -> Option<usize> {
    list.iter()
        .position(|t| !matches!(t.ty, Ty::Space | Ty::Comment | Ty::Newline))
}

/// getPrevProps(parent)
fn prev_props<'b, 'a>(parent: Option<&'b mut Node<'a>>) -> Option<&'b mut BVec<'a, Tok<'a>>> {
    match parent? {
        Node::Document(d) => Some(&mut d.start),
        Node::BlockMap(c) => {
            let it = c.items.last_mut()?;
            if it.sep.is_some() {
                it.sep.as_mut()
            } else {
                Some(&mut it.start)
            }
        }
        Node::BlockSeq(c) => Some(&mut c.items.last_mut()?.start),
        _ => None,
    }
}

/// `getFirstKeyStartProps(prev)`: splices the tail out of `prev`.
fn first_key_start_props<'a>(
    prev: Option<&mut BVec<'a, Tok<'a>>>,
    bump: &'a Bump,
) -> BVec<'a, Tok<'a>> {
    let Some(prev) = prev else {
        return BVec::new_in(bump);
    };
    if prev.is_empty() {
        return BVec::new_in(bump);
    }
    let mut i = prev.len() as isize;
    loop {
        i -= 1;
        if i < 0 {
            break;
        }
        if let Some(t) = prev.get(i as usize)
            && matches!(
                t.ty,
                Ty::DocStart | Ty::ExplicitKeyInd | Ty::MapValueInd | Ty::SeqItemInd | Ty::Newline
            )
        {
            break;
        }
    }
    let mut i = (i + 1) as usize;
    while prev.get(i).is_some_and(|t| t.ty == Ty::Space) {
        i += 1;
    }
    prev.split_off(i.min(prev.len()))
}

fn fix_flow_seq_items<'a>(fc: &mut FlowCollection<'a>, bump: &'a Bump) {
    if fc.start.ty != Ty::FlowSeqStart {
        return;
    }
    for it in &mut fc.items {
        let Some(sep) = it.sep.as_ref() else { continue };
        if it.value.is_none()
            && !includes_token(&it.start, Ty::ExplicitKeyInd)
            && !includes_token(sep, Ty::MapValueInd)
        {
            let sep = it.sep.take().unwrap_or_else(|| BVec::new_in(bump));
            // if (it.key) it.value = it.key; delete it.key
            if let Key::Node(k) = std::mem::replace(&mut it.key, Key::Absent) {
                it.value = Some(k);
            }
            match it.value.as_deref_mut() {
                Some(Node::Scalar(s)) => match s.end.as_mut() {
                    Some(e) => e.extend(sep),
                    None => s.end = Some(sep),
                },
                Some(Node::Flow(f)) => f.end.extend(sep),
                _ => it.start.extend(sep),
            }
        }
    }
}

struct Parser<'a> {
    bump: &'a Bump,
    at_new_line: bool,
    reparented_collection: bool,
    indent: usize,
    offset: usize,
    on_key_line: bool,
    stack: Vec<Node<'a>>,
    source: &'a str,
    ty: Ty,
    out: Vec<Node<'a>>,
    /// LineCounter.lineStarts (only when requested)
    line_starts: Option<Vec<usize>>,
}

pub struct ParseResult<'a> {
    pub tokens: Vec<Node<'a>>,
    pub line_starts: Option<Vec<usize>>,
}

impl ParseResult<'_> {
    /// A line index built from the parser's `LineCounter` callbacks, when enabled.
    #[must_use]
    pub fn line_index(&self, text: &str) -> Option<crate::LineIndex> {
        self.line_starts
            .as_deref()
            .map(|starts| crate::LineIndex::from_parser_starts(text, starts))
    }
}

/// Parse a whole YAML stream (the equivalent of `[...new Parser(lc.addNewLine).parse(src)]`).
pub fn parse<'a>(src: &'a str, count_lines: bool, bump: &'a Bump) -> ParseResult<'a> {
    parse_with_depth(src, count_lines, bump).0
}

pub(crate) fn parse_with_depth<'a>(
    src: &'a str,
    count_lines: bool,
    bump: &'a Bump,
) -> (ParseResult<'a>, Option<usize>) {
    let mut p = Parser {
        bump,
        at_new_line: true,
        reparented_collection: false,
        indent: 0,
        offset: 0,
        on_key_line: false,
        stack: Vec::new(),
        source: "",
        ty: Ty::Scalar,
        out: Vec::new(),
        line_starts: if count_lines { Some(vec![0]) } else { None },
    };
    {
        let mut lx = Lexer::new(src, |ty, source| p.next(ty, source));
        lx.lex();
    }
    p.end();
    // Every collection on an ancestor path occupied a stack slot at the same time,
    // unless a finished collection became the key of a new map. The stack never shrinks its capacity.
    let depth_bound = (!p.reparented_collection).then_some(p.stack.capacity());
    (
        ParseResult {
            tokens: p.out,
            line_starts: p.line_starts,
        },
        depth_bound,
    )
}

/// LineCounter.linePos: 1-indexed { line, col } (line 0 when before the first newline).
pub fn line_pos(line_starts: &[usize], offset: usize) -> (usize, usize) {
    let (mut low, mut high) = (0usize, line_starts.len());
    while low < high {
        let mid = usize::midpoint(low, high);
        if line_starts.get(mid).is_some_and(|&s| s < offset) {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    if line_starts.get(low) == Some(&offset) {
        return (low + 1, 1);
    }
    if low == 0 {
        return (0, offset);
    }
    let prev = line_starts.get(low - 1).copied().unwrap_or(0);
    (low, offset.saturating_sub(prev) + 1)
}

impl<'a> Parser<'a> {
    fn on_new_line(&mut self, offset: usize) {
        if let Some(ls) = self.line_starts.as_mut() {
            ls.push(offset);
        }
    }

    fn on_newlines_in(&mut self, source: &str) {
        if let Some(starts) = &mut self.line_starts {
            let base = self.offset + 1;
            starts.extend(source.match_indices('\n').map(|(i, _)| base + i));
        }
    }

    fn next(&mut self, ty: Option<Ty>, source: &'a str) {
        self.source = source;
        let Some(ty) = ty else {
            self.unknown_token(source);
            return;
        };
        self.ty = ty;
        if ty == Ty::Scalar {
            self.at_new_line = false;
        }
        self.step();
        match ty {
            Ty::Scalar => {}
            Ty::Newline => {
                self.at_new_line = true;
                self.indent = 0;
                self.on_new_line(self.offset + source.len());
            }
            Ty::Space => {
                if self.at_new_line && source.as_bytes().first() == Some(&b' ') {
                    self.indent += source.len();
                }
            }
            Ty::ExplicitKeyInd | Ty::MapValueInd | Ty::SeqItemInd => {
                if self.at_new_line {
                    self.indent += source.len();
                }
            }
            Ty::DocMode | Ty::FlowErrorEnd => return,
            _ => self.at_new_line = false,
        }
        self.offset += source.len();
    }

    #[cold]
    fn unknown_token(&mut self, source: &'a str) {
        let message = &*self.bump.alloc_str(&errors::not_a_yaml_token(source));
        self.pop(Some(Node::Error {
            offset: self.offset,
            message,
            source,
        }));
        self.offset += source.len();
    }

    fn end(&mut self) {
        while !self.stack.is_empty() {
            self.pop(None);
        }
    }

    fn source_token(&self) -> Tok<'a> {
        Tok {
            ty: self.ty,
            offset: self.offset,
            indent: self.indent,
            source: self.source,
        }
    }

    fn step(&mut self) {
        let top = self.stack.last();
        if self.ty == Ty::DocEnd && !matches!(top, Some(Node::DocEnd(_))) {
            while !self.stack.is_empty() {
                self.pop(None);
            }
            self.stack.push(Node::DocEnd(DocEnd {
                offset: self.offset,
                source: self.source,
                end: None,
            }));
            return;
        }
        match top {
            None => self.stream(),
            Some(Node::Document(_)) => self.document(),
            Some(Node::Scalar(_)) => self.scalar(),
            Some(Node::BlockScalar(_)) => self.block_scalar(),
            Some(Node::BlockMap(_)) => self.block_map(),
            Some(Node::BlockSeq(_)) => self.block_sequence(),
            Some(Node::Flow(_)) => self.flow_collection(),
            Some(Node::DocEnd(_)) => self.document_end(),
            Some(_) => self.pop(None),
        }
    }

    fn pop(&mut self, error: Option<Node<'a>>) {
        let bump = self.bump;
        let token = match error {
            Some(e) => e,
            None => {
                if let Some(t) = self.stack.pop() {
                    t
                } else {
                    self.out.push(Node::Error {
                        offset: self.offset,
                        message: errors::POP_EMPTY_STACK,
                        source: "",
                    });
                    return;
                }
            }
        };
        if self.stack.is_empty() {
            self.out.push(token);
            return;
        }
        let mut token = token;
        let top_indent = self.stack.last().and_then(super::tokens::Node::indent);
        let top_is_doc = matches!(self.stack.last(), Some(Node::Document(_)));
        match &mut token {
            Node::BlockScalar(bs) => {
                // Block scalars use their parent rather than header indent
                bs.indent = top_indent.unwrap_or(0);
            }
            Node::Flow(fc) => {
                if top_is_doc {
                    // Ignore all indent for top-level flow collections
                    fc.indent = 0;
                }
                fix_flow_seq_items(fc, bump);
            }
            _ => {}
        }
        let is_coll = matches!(token, Node::BlockMap(_) | Node::BlockSeq(_));
        let Some(top) = self.stack.last_mut() else {
            return;
        };
        match top {
            Node::Document(d) => d.value = Some(bump.alloc(token)),
            Node::BlockScalar(b) => b.props.push(Prop::Node(bump.alloc(token))), // error
            Node::BlockMap(c) => {
                let Some(it) = c.items.last_mut() else { return };
                if it.value.is_some() {
                    c.items.push(Item::pair(
                        BVec::new_in(bump),
                        Key::Node(bump.alloc(token)),
                        BVec::new_in(bump),
                    ));
                    self.on_key_line = true;
                    return;
                } else if it.sep.is_some() {
                    it.value = Some(bump.alloc(token));
                } else {
                    it.key = Key::Node(bump.alloc(token));
                    it.sep = Some(BVec::new_in(bump));
                    self.on_key_line = !it.explicit_key;
                    return;
                }
            }
            Node::BlockSeq(c) => {
                let Some(it) = c.items.last_mut() else { return };
                if it.value.is_some() {
                    let mut ni = Item::new(BVec::new_in(bump));
                    ni.value = Some(bump.alloc(token));
                    c.items.push(ni);
                } else {
                    it.value = Some(bump.alloc(token));
                }
            }
            Node::Flow(f) => {
                match f.items.last_mut() {
                    Some(it) if it.value.is_none() => {
                        if it.sep.is_some() {
                            it.value = Some(bump.alloc(token));
                        } else {
                            it.key = Key::Node(bump.alloc(token));
                            it.sep = Some(BVec::new_in(bump));
                        }
                    }
                    _ => f.items.push(Item::pair(
                        BVec::new_in(bump),
                        Key::Node(bump.alloc(token)),
                        BVec::new_in(bump),
                    )),
                }
                return;
            }
            _ => {
                // "should not happen" default in JS: pop(); pop(token)
                self.pop(None);
                self.pop(Some(token));
                return;
            }
        }
        if !is_coll {
            return;
        }
        // Post-processing: trailing comment-only item of a just-closed block collection moves to the parent.
        let Some(top) = self.stack.last_mut() else {
            return;
        };
        let taken: Option<BVec<'a, Tok<'a>>> = {
            let placed: Option<&mut Node<'a>> = match top {
                Node::Document(d) => d.value.as_deref_mut(),
                Node::BlockMap(c) | Node::BlockSeq(c) => {
                    c.items.last_mut().and_then(|i| i.value.as_deref_mut())
                }
                _ => None,
            };
            match placed {
                Some(Node::BlockMap(tc) | Node::BlockSeq(tc)) => {
                    let tindent = tc.indent;
                    let ok = tc.items.last().is_some_and(|last| {
                        last.sep.is_none()
                            && last.value.is_none()
                            && !last.start.is_empty()
                            && find_non_empty_index(&last.start).is_none()
                            && (tindent == 0
                                || last
                                    .start
                                    .iter()
                                    .all(|st| st.ty != Ty::Comment || st.indent < tindent))
                    });
                    if ok {
                        tc.items.pop().map(|i| i.start)
                    } else {
                        None
                    }
                }
                _ => None,
            }
        };
        if let Some(start) = taken {
            match top {
                Node::Document(d) => d.end = Some(start),
                Node::BlockMap(c) | Node::BlockSeq(c) => c.items.push(Item::new(start)),
                _ => {}
            }
        }
    }

    fn stream(&mut self) {
        let bump = self.bump;
        match self.ty {
            Ty::DirectiveLine => self.out.push(Node::Directive {
                offset: self.offset,
                source: self.source,
            }),
            Ty::ByteOrderMark | Ty::Space | Ty::Comment | Ty::Newline => {
                let st = self.source_token();
                self.out.push(Node::Source(st));
            }
            Ty::DocMode | Ty::DocStart => {
                let mut doc = Document {
                    offset: self.offset,
                    start: BVec::new_in(bump),
                    value: None,
                    end: None,
                };
                if self.ty == Ty::DocStart {
                    doc.start.push(self.source_token());
                }
                self.stack.push(Node::Document(doc));
            }
            _ => {
                let message = &*self
                    .bump
                    .alloc_str(&errors::unexpected_token_in(self.ty.as_str(), "stream"));
                self.out.push(Node::Error {
                    offset: self.offset,
                    message,
                    source: self.source,
                });
            }
        }
    }

    fn document(&mut self) {
        let st = self.source_token();
        let Some(Node::Document(doc)) = self.stack.last_mut() else {
            return;
        };
        if doc.value.is_some() {
            return self.line_end();
        }
        match self.ty {
            Ty::DocStart => {
                if find_non_empty_index(&doc.start).is_some() {
                    self.pop(None);
                    self.step();
                } else {
                    doc.start.push(st);
                }
                return;
            }
            Ty::Anchor | Ty::Tag | Ty::Space | Ty::Comment | Ty::Newline => {
                doc.start.push(st);
                return;
            }
            _ => {}
        }
        if let Some(bv) = self.start_block_value() {
            self.stack.push(bv);
        } else {
            let message = &*self
                .bump
                .alloc_str(&errors::unexpected_token_in(self.ty.as_str(), "document"));
            self.out.push(Node::Error {
                offset: self.offset,
                message,
                source: self.source,
            });
        }
    }

    fn scalar(&mut self) {
        let bump = self.bump;
        if self.ty == Ty::MapValueInd {
            let st = self.source_token();
            let Some(Node::Scalar(mut scalar)) = self.stack.pop() else {
                return;
            };
            let start = first_key_start_props(prev_props(self.stack.last_mut()), bump);
            let sep = if let Some(mut e) = scalar.end.take() {
                e.push(st);
                e
            } else {
                pair_separator(st, bump)
            };
            let map = Collection {
                offset: scalar.offset,
                indent: scalar.indent,
                items: bumpalo::vec![in bump; Item::pair(
                    start,
                    Key::Node(bump.alloc(Node::Scalar(scalar))),
                    sep,
                )],
            };
            self.on_key_line = true;
            self.stack.push(Node::BlockMap(map));
        } else {
            self.line_end();
        }
    }

    fn block_scalar(&mut self) {
        let st = self.source_token();
        match self.ty {
            Ty::Space | Ty::Comment | Ty::Newline => {
                if let Some(Node::BlockScalar(b)) = self.stack.last_mut() {
                    b.props.push(Prop::Tok(st));
                }
            }
            Ty::Scalar => {
                if let Some(Node::BlockScalar(b)) = self.stack.last_mut() {
                    b.source = self.source;
                }
                // block-scalar source includes trailing newline
                self.at_new_line = true;
                self.indent = 0;
                let src = self.source;
                self.on_newlines_in(src);
                self.pop(None);
            }
            _ => {
                self.pop(None);
                self.step();
            }
        }
    }

    fn at_indented_comment(&self, start: &[Tok<'_>], indent: usize) -> bool {
        if self.ty != Ty::Comment {
            return false;
        }
        if self.indent <= indent {
            return false;
        }
        start
            .iter()
            .all(|st| matches!(st.ty, Ty::Newline | Ty::Space))
    }

    fn block_map(&mut self) {
        let bump = self.bump;
        let st = self.source_token();
        let ty = self.ty;
        let cur_indent = self.indent;
        let cur_offset = self.offset;
        let map_indent = match self.stack.last() {
            Some(Node::BlockMap(m)) => m.indent,
            _ => return,
        };
        // Phase 1: newline / space / comment
        if matches!(ty, Ty::Newline | Ty::Space | Ty::Comment) {
            let indented_comment = ty == Ty::Comment && {
                let Some(Node::BlockMap(map)) = self.stack.last() else {
                    return;
                };
                let Some(it) = map.items.last() else { return };
                it.value.is_none()
                    && it.sep.is_none()
                    && self.at_indented_comment(&it.start, map_indent)
            };
            let Some(Node::BlockMap(map)) = self.stack.last_mut() else {
                return;
            };
            if ty == Ty::Newline {
                self.on_key_line = false;
                let Some(it) = map.items.last_mut() else {
                    return;
                };
                if it.value.is_some() {
                    let lc = it
                        .value
                        .as_deref_mut()
                        .and_then(|v| v.end_mut())
                        .and_then(|e| e.last().map(|t| t.ty == Ty::Comment))
                        .unwrap_or(false);
                    if lc {
                        if let Some(e) = it.value.as_deref_mut().and_then(|v| v.end_mut()) {
                            e.push(st);
                        }
                    } else {
                        map.items.push(Item::new(bumpalo::vec![in bump; st]));
                    }
                } else if let Some(sep) = it.sep.as_mut() {
                    sep.push(st);
                } else {
                    it.start.push(st);
                }
                return;
            }
            let Some(it) = map.items.last_mut() else {
                return;
            };
            if it.value.is_some() {
                map.items.push(Item::new(bumpalo::vec![in bump; st]));
            } else if let Some(sep) = it.sep.as_mut() {
                sep.push(st);
            } else {
                if indented_comment {
                    let n = map.items.len();
                    let has_prev_end = n >= 2
                        && map
                            .items
                            .get_mut(n - 2)
                            .and_then(|i| i.value.as_deref_mut())
                            .and_then(|v| v.end_mut())
                            .is_some();
                    if has_prev_end {
                        let last = map.items.pop();
                        if let (Some(last), Some(prev)) = (last, map.items.last_mut())
                            && let Some(end) = prev.value.as_deref_mut().and_then(|v| v.end_mut())
                        {
                            end.extend(last.start);
                            end.push(st);
                        }
                        return;
                    }
                }
                let Some(it) = map.items.last_mut() else {
                    return;
                };
                it.start.push(st);
            }
            return;
        }

        if cur_indent >= map_indent {
            let is_scalar_ty = matches!(
                ty,
                Ty::Alias | Ty::Scalar | Ty::SingleQuotedScalar | Ty::DoubleQuotedScalar
            );
            let fs = if is_scalar_ty {
                Some(self.flow_scalar(ty))
            } else {
                None
            };
            let at_map_indent = !self.on_key_line && cur_indent == map_indent;
            let mut pending: Option<Node<'a>> = None;
            let default_start: Option<BVec<'a, Tok<'a>>>;
            {
                let Some(Node::BlockMap(map)) = self.stack.last_mut() else {
                    return;
                };
                let Some(it) = map.items.last_mut() else {
                    return;
                };
                let at_next_item =
                    at_map_indent && (it.sep.is_some() || it.explicit_key) && ty != Ty::SeqItemInd;
                // For empty nodes, assign newline-separated not indented empty tokens to following node
                let mut start: BVec<'a, Tok<'a>> = BVec::new_in(bump);
                if at_next_item
                    && it.value.is_none()
                    && let Some(sep) = it.sep.as_mut()
                {
                    let mut first_newline = false;
                    let mut second_newline = None;
                    for (i, s) in sep.iter().enumerate() {
                        match s.ty {
                            Ty::Newline => {
                                if first_newline {
                                    second_newline.get_or_insert(i);
                                }
                                first_newline = true;
                            }
                            Ty::Space => {}
                            Ty::Comment if s.indent <= map_indent => {}
                            _ => {
                                first_newline = false;
                                second_newline = None;
                            }
                        }
                    }
                    if let Some(second) = second_newline {
                        start = sep.split_off(second);
                    }
                }
                match ty {
                    Ty::Anchor | Ty::Tag => {
                        if at_next_item || it.value.is_some() {
                            start.push(st);
                            map.items.push(Item::new(start));
                            self.on_key_line = true;
                        } else if let Some(sep) = it.sep.as_mut() {
                            sep.push(st);
                        } else {
                            it.start.push(st);
                        }
                        return;
                    }
                    Ty::ExplicitKeyInd => {
                        if it.sep.is_none() && !it.explicit_key {
                            it.start.push(st);
                            it.explicit_key = true;
                        } else if at_next_item || it.value.is_some() {
                            start.push(st);
                            let mut ni = Item::new(start);
                            ni.explicit_key = true;
                            map.items.push(ni);
                        } else {
                            let mut ni = Item::new(bumpalo::vec![in bump; st]);
                            ni.explicit_key = true;
                            pending = Some(Node::BlockMap(Collection {
                                offset: cur_offset,
                                indent: cur_indent,
                                items: bumpalo::vec![in bump; ni],
                            }));
                        }
                        self.on_key_line = true;
                        if let Some(p) = pending {
                            self.stack.push(p);
                        }
                        return;
                    }
                    Ty::MapValueInd => {
                        let mk = |start: BVec<'a, Tok<'a>>| {
                            Node::BlockMap(Collection {
                                offset: cur_offset,
                                indent: cur_indent,
                                items: bumpalo::vec![in bump; Item::pair(start, Key::Null, pair_separator(st, bump))],
                            })
                        };
                        if it.explicit_key {
                            if it.sep.is_none() {
                                if includes_token(&it.start, Ty::Newline) {
                                    it.key = Key::Null;
                                    it.sep = Some(pair_separator(st, bump));
                                } else {
                                    let s2 = first_key_start_props(Some(&mut it.start), bump);
                                    pending = Some(mk(s2));
                                }
                            } else if it.value.is_some() {
                                map.items.push(Item::pair(
                                    BVec::new_in(bump),
                                    Key::Null,
                                    pair_separator(st, bump),
                                ));
                            } else if it
                                .sep
                                .as_deref()
                                .is_some_and(|s| includes_token(s, Ty::MapValueInd))
                            {
                                pending = Some(mk(start));
                            } else if matches!(&it.key, Key::Node(k) if k.is_flow_token())
                                && !it
                                    .sep
                                    .as_deref()
                                    .is_some_and(|s| includes_token(s, Ty::Newline))
                            {
                                let s2 = first_key_start_props(Some(&mut it.start), bump);
                                let key = std::mem::replace(&mut it.key, Key::Absent);
                                self.reparented_collection |=
                                    matches!(&key, Key::Node(k) if matches!(**k, Node::Flow(_)));
                                let mut sep = it.sep.take().unwrap_or_else(|| BVec::new_in(bump));
                                sep.push(st);
                                pending = Some(Node::BlockMap(Collection {
                                    offset: cur_offset,
                                    indent: cur_indent,
                                    items: bumpalo::vec![in bump; Item::pair(s2, key, sep)],
                                }));
                            } else if !start.is_empty() {
                                // Not actually at next item
                                if let Some(sep) = it.sep.as_mut() {
                                    sep.extend(start);
                                    sep.push(st);
                                }
                            } else if let Some(sep) = it.sep.as_mut() {
                                sep.push(st);
                            }
                        } else if it.sep.is_none() {
                            it.key = Key::Null;
                            it.sep = Some(pair_separator(st, bump));
                        } else if it.value.is_some() || at_next_item {
                            map.items
                                .push(Item::pair(start, Key::Null, pair_separator(st, bump)));
                        } else if it
                            .sep
                            .as_deref()
                            .is_some_and(|s| includes_token(s, Ty::MapValueInd))
                        {
                            pending = Some(mk(BVec::new_in(bump)));
                        } else if let Some(sep) = it.sep.as_mut() {
                            sep.push(st);
                        }
                        self.on_key_line = true;
                        if let Some(p) = pending {
                            self.stack.push(p);
                        }
                        return;
                    }
                    Ty::Alias | Ty::Scalar | Ty::SingleQuotedScalar | Ty::DoubleQuotedScalar => {
                        let Some(fs) = fs else { return };
                        if at_next_item || it.value.is_some() {
                            map.items.push(Item::pair(
                                start,
                                Key::Node(bump.alloc(fs)),
                                BVec::new_in(bump),
                            ));
                            self.on_key_line = true;
                        } else if it.sep.is_some() {
                            self.stack.push(fs);
                        } else {
                            it.key = Key::Node(bump.alloc(fs));
                            it.sep = Some(BVec::new_in(bump));
                            self.on_key_line = true;
                        }
                        return;
                    }
                    _ => default_start = Some(start),
                }
            }
            if let Some(start) = default_start
                && let Some(bv) = self.start_block_value()
            {
                if matches!(bv, Node::BlockSeq(_)) {
                    let err = {
                        let Some(Node::BlockMap(map)) = self.stack.last() else {
                            return;
                        };
                        let Some(it) = map.items.last() else { return };
                        !it.explicit_key
                            && it
                                .sep
                                .as_deref()
                                .is_some_and(|s| !includes_token(s, Ty::Newline))
                    };
                    if err {
                        self.pop(Some(Node::Error {
                            offset: self.offset,
                            message: errors::SEQ_IND_SAME_LINE_AS_KEY,
                            source: self.source,
                        }));
                        return;
                    }
                } else if at_map_indent
                    && let Some(Node::BlockMap(map)) = self.stack.last_mut()
                    // eemeli/yaml#700: a key after a blank or comment line joins the last item.
                    && (!start.is_empty()
                        || map.items.last().is_some_and(|it| it.sep.is_some() || it.explicit_key))
                {
                    map.items.push(Item::new(start));
                }
                self.stack.push(bv);
                return;
            }
        }
        self.pop(None);
        self.step();
    }

    fn block_sequence(&mut self) {
        let bump = self.bump;
        let st = self.source_token();
        let ty = self.ty;
        let cur_indent = self.indent;
        let seq_indent = match self.stack.last() {
            Some(Node::BlockSeq(m)) => m.indent,
            _ => return,
        };
        let indented_comment = {
            let Some(Node::BlockSeq(seq)) = self.stack.last() else {
                return;
            };
            let Some(it) = seq.items.last() else { return };
            it.value.is_none() && self.at_indented_comment(&it.start, seq_indent)
        };
        'sw: {
            let Some(Node::BlockSeq(seq)) = self.stack.last_mut() else {
                return;
            };
            let Some(it) = seq.items.last_mut() else {
                return;
            };
            match ty {
                Ty::Newline => {
                    if it.value.is_some() {
                        let lc = it
                            .value
                            .as_deref_mut()
                            .and_then(|v| v.end_mut())
                            .and_then(|e| e.last().map(|t| t.ty == Ty::Comment))
                            .unwrap_or(false);
                        if lc {
                            if let Some(e) = it.value.as_deref_mut().and_then(|v| v.end_mut()) {
                                e.push(st);
                            }
                        } else {
                            seq.items.push(Item::new(bumpalo::vec![in bump; st]));
                        }
                    } else {
                        it.start.push(st);
                    }
                    return;
                }
                Ty::Space | Ty::Comment => {
                    if it.value.is_some() {
                        seq.items.push(Item::new(bumpalo::vec![in bump; st]));
                    } else {
                        if indented_comment {
                            let n = seq.items.len();
                            let has_prev_end = n >= 2
                                && seq
                                    .items
                                    .get_mut(n - 2)
                                    .and_then(|i| i.value.as_deref_mut())
                                    .and_then(|v| v.end_mut())
                                    .is_some();
                            if has_prev_end {
                                let last = seq.items.pop();
                                if let (Some(last), Some(prev)) = (last, seq.items.last_mut())
                                    && let Some(end) =
                                        prev.value.as_deref_mut().and_then(|v| v.end_mut())
                                {
                                    end.extend(last.start);
                                    end.push(st);
                                }
                                return;
                            }
                        }
                        let Some(it) = seq.items.last_mut() else {
                            return;
                        };
                        it.start.push(st);
                    }
                    return;
                }
                Ty::Anchor | Ty::Tag => {
                    if it.value.is_some() || cur_indent <= seq_indent {
                        break 'sw;
                    }
                    it.start.push(st);
                    return;
                }
                Ty::SeqItemInd => {
                    if cur_indent != seq_indent {
                        break 'sw;
                    }
                    if it.value.is_some() || includes_token(&it.start, Ty::SeqItemInd) {
                        seq.items.push(Item::new(bumpalo::vec![in bump; st]));
                    } else {
                        it.start.push(st);
                    }
                    return;
                }
                _ => {}
            }
        }
        if cur_indent > seq_indent
            && let Some(bv) = self.start_block_value()
        {
            self.stack.push(bv);
            return;
        }
        self.pop(None);
        self.step();
    }

    fn flow_collection(&mut self) {
        let bump = self.bump;
        let st = self.source_token();
        let ty = self.ty;
        if ty == Ty::FlowErrorEnd {
            loop {
                self.pop(None);
                if !matches!(self.stack.last(), Some(Node::Flow(_))) {
                    break;
                }
            }
            return;
        }
        let end_empty = match self.stack.last() {
            Some(Node::Flow(f)) => f.end.is_empty(),
            _ => return,
        };
        if end_empty {
            let is_scalar_ty = matches!(
                ty,
                Ty::Alias | Ty::Scalar | Ty::SingleQuotedScalar | Ty::DoubleQuotedScalar
            );
            let fs = if is_scalar_ty {
                Some(self.flow_scalar(ty))
            } else {
                None
            };
            let mut push_fs: Option<Node<'a>> = None;
            {
                let Some(Node::Flow(fc)) = self.stack.last_mut() else {
                    return;
                };
                match ty {
                    Ty::Comma | Ty::ExplicitKeyInd => {
                        match fc.items.last_mut() {
                            Some(it) if it.sep.is_none() => it.start.push(st),
                            _ => fc.items.push(Item::new(bumpalo::vec![in bump; st])),
                        }
                        return;
                    }
                    Ty::MapValueInd => {
                        match fc.items.last_mut() {
                            Some(it) if it.value.is_none() => {
                                if let Some(sep) = it.sep.as_mut() {
                                    sep.push(st);
                                } else {
                                    it.key = Key::Null;
                                    it.sep = Some(pair_separator(st, bump));
                                }
                            }
                            _ => fc.items.push(Item::pair(
                                BVec::new_in(bump),
                                Key::Null,
                                pair_separator(st, bump),
                            )),
                        }
                        return;
                    }
                    Ty::Space | Ty::Comment | Ty::Newline | Ty::Anchor | Ty::Tag => {
                        match fc.items.last_mut() {
                            Some(it) if it.value.is_none() => {
                                if let Some(sep) = it.sep.as_mut() {
                                    sep.push(st);
                                } else {
                                    it.start.push(st);
                                }
                            }
                            _ => fc.items.push(Item::new(bumpalo::vec![in bump; st])),
                        }
                        return;
                    }
                    Ty::Alias | Ty::Scalar | Ty::SingleQuotedScalar | Ty::DoubleQuotedScalar => {
                        let Some(fs) = fs else { return };
                        match fc.items.last_mut() {
                            Some(it) if it.value.is_none() => {
                                if it.sep.is_some() {
                                    push_fs = Some(fs);
                                } else {
                                    it.key = Key::Node(bump.alloc(fs));
                                    it.sep = Some(BVec::new_in(bump));
                                }
                            }
                            _ => fc.items.push(Item::pair(
                                BVec::new_in(bump),
                                Key::Node(bump.alloc(fs)),
                                BVec::new_in(bump),
                            )),
                        }
                    }
                    Ty::FlowMapEnd | Ty::FlowSeqEnd => {
                        fc.end.push(st);
                        return;
                    }
                    _ => {}
                }
            }
            if let Some(fs) = push_fs {
                self.stack.push(fs);
                return;
            }
            if is_scalar_ty {
                return;
            }
            if let Some(bv) = self.start_block_value() {
                self.stack.push(bv);
            } else {
                self.pop(None);
                self.step();
            }
        } else {
            let n = self.stack.len();
            if n < 2 {
                return; // JS would throw (no parent); cannot happen
            }
            let (fc_indent, branch1, branch2) = {
                let (Some(parent), Some(top)) = (self.stack.get(n - 2), self.stack.get(n - 1))
                else {
                    return;
                };
                let fc_indent = match top {
                    Node::Flow(f) => f.indent,
                    _ => return,
                };
                let b1 = match parent {
                    Node::BlockMap(p) => {
                        (ty == Ty::MapValueInd && p.indent == fc_indent)
                            || (ty == Ty::Newline
                                && p.items.last().is_some_and(|i| i.sep.is_none()))
                    }
                    _ => false,
                };
                let b2 = ty == Ty::MapValueInd && !matches!(parent, Node::Flow(_));
                (fc_indent, b1, b2)
            };
            let _ = fc_indent;
            if branch1 {
                self.pop(None);
                self.step();
            } else if branch2 {
                let Some(Node::Flow(mut fc)) = self.stack.pop() else {
                    return;
                };
                self.reparented_collection = true;
                let start = first_key_start_props(prev_props(self.stack.last_mut()), bump);
                fix_flow_seq_items(&mut fc, bump);
                let sep = if fc.end.len() > 1 {
                    let mut sep = fc.end.split_off(1);
                    sep.push(st);
                    sep
                } else {
                    pair_separator(st, bump)
                };
                let map = Collection {
                    offset: fc.offset,
                    indent: fc.indent,
                    items: bumpalo::vec![in bump; Item::pair(start, Key::Node(bump.alloc(Node::Flow(fc))), sep)],
                };
                self.on_key_line = true;
                self.stack.push(Node::BlockMap(map));
            } else {
                self.line_end();
            }
        }
    }

    fn flow_scalar(&mut self, ty: Ty) -> Node<'a> {
        let src = self.source;
        self.on_newlines_in(src);
        Node::Scalar(Scalar {
            ty,
            offset: self.offset,
            indent: self.indent,
            source: src,
            end: None,
        })
    }

    fn start_block_value(&mut self) -> Option<Node<'a>> {
        let bump = self.bump;
        let st = self.source_token();
        match self.ty {
            Ty::Alias | Ty::Scalar | Ty::SingleQuotedScalar | Ty::DoubleQuotedScalar => {
                Some(self.flow_scalar(self.ty))
            }
            Ty::BlockScalarHeader => Some(Node::BlockScalar(BlockScalar {
                offset: self.offset,
                indent: self.indent,
                props: bumpalo::vec![in bump; Prop::Tok(st)],
                source: "",
            })),
            Ty::FlowMapStart | Ty::FlowSeqStart => Some(Node::Flow(FlowCollection {
                offset: self.offset,
                indent: self.indent,
                start: st,
                items: BVec::new_in(bump),
                end: BVec::new_in(bump),
            })),
            Ty::SeqItemInd => Some(Node::BlockSeq(Collection {
                offset: self.offset,
                indent: self.indent,
                items: bumpalo::vec![in bump; Item::new(bumpalo::vec![in bump; st])],
            })),
            Ty::ExplicitKeyInd => {
                self.on_key_line = true;
                let mut start = first_key_start_props(prev_props(self.stack.last_mut()), bump);
                start.push(st);
                let mut it = Item::new(start);
                it.explicit_key = true;
                Some(Node::BlockMap(Collection {
                    offset: self.offset,
                    indent: self.indent,
                    items: bumpalo::vec![in bump; it],
                }))
            }
            Ty::MapValueInd => {
                self.on_key_line = true;
                let start = first_key_start_props(prev_props(self.stack.last_mut()), bump);
                Some(Node::BlockMap(Collection {
                    offset: self.offset,
                    indent: self.indent,
                    items: bumpalo::vec![in bump; Item::pair(start, Key::Null, pair_separator(st, bump))],
                }))
            }
            _ => None,
        }
    }

    fn document_end(&mut self) {
        let bump = self.bump;
        if self.ty != Ty::DocMode {
            let st = self.source_token();
            if let Some(Node::DocEnd(d)) = self.stack.last_mut() {
                d.end.get_or_insert_with(|| BVec::new_in(bump)).push(st);
            }
            if self.ty == Ty::Newline {
                self.pop(None);
            }
        }
    }

    fn line_end(&mut self) {
        let bump = self.bump;
        let st = self.source_token();
        match self.ty {
            Ty::Comma
            | Ty::DocStart
            | Ty::DocEnd
            | Ty::FlowSeqEnd
            | Ty::FlowMapEnd
            | Ty::MapValueInd => {
                self.pop(None);
                self.step();
            }
            _ => {
                if self.ty == Ty::Newline {
                    self.on_key_line = false;
                }
                // all other values are errors
                match self.stack.last_mut() {
                    Some(Node::Scalar(s)) => {
                        s.end.get_or_insert_with(|| BVec::new_in(bump)).push(st);
                    }
                    Some(Node::Document(d)) => {
                        d.end.get_or_insert_with(|| BVec::new_in(bump)).push(st);
                    }
                    Some(Node::Flow(f)) => f.end.push(st),
                    Some(Node::DocEnd(d)) => {
                        d.end.get_or_insert_with(|| BVec::new_in(bump)).push(st);
                    }
                    _ => {}
                }
                if self.ty == Ty::Newline {
                    self.pop(None);
                }
            }
        }
    }
}
