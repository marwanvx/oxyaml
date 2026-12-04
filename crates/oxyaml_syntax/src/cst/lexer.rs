//! Port of eemeli/yaml v2.8.3 src/parse/lexer.ts.
//!
//! JS string-indexing notes (the lexer works on UTF-8 bytes here, JS on UTF-16 units):
//! - Every character the lexer *tests* is ASCII (space, tab, CR, LF, indicators, quotes, ...), and
//!   every position it *stops* at follows such a character, so byte positions always fall on
//!   char boundaries and give the same token boundaries as UTF-16 positions.
//! - The only non-ASCII char it names is the BOM (U+FEFF): JS "1 unit" becomes 3 bytes.
//! - A JS lexeme length ("source.length", used for offsets) is a UTF-16 count; here it is bytes,
//!   which is what the oxyaml API wants. cst-dump.mjs converts JS offsets to bytes to compare.
//! - JS "undefined" (reading past the end) is modelled as `None` from `at()`.
//! - `Lexer.lex(source, incomplete)` is ported for complete input only (atEnd = true), so every
//!   "if (!ch && !this.atEnd) return setNext(..)" buffering path is dropped: it can never run.
//! - `const [ch0, ch1] = this.peek(2)` destructures by code point in JS; bytewise gives the same
//!   decisions because the tests only match ASCII.

use super::tokens::{Ty, token_type};

pub const BOM: &str = "\u{FEFF}";
pub const DOCUMENT: &str = "\x02";
pub const FLOW_END: &str = "\x18";
pub const SCALAR: &str = "\x1f";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Stream,
    Doc,
    Flow,
}

#[inline]
fn is_empty(ch: Option<u8>) -> bool {
    matches!(ch, None | Some(b' ' | b'\n' | b'\r' | b'\t'))
}

#[inline]
fn is_flow_ind(ch: Option<u8>) -> bool {
    matches!(ch, Some(b',' | b'[' | b']' | b'{' | b'}'))
}

#[inline]
fn is_not_anchor_char(ch: Option<u8>) -> bool {
    match ch {
        None => true,
        Some(c) => matches!(
            c,
            b' ' | b',' | b'[' | b']' | b'{' | b'}' | b'\n' | b'\r' | b'\t'
        ),
    }
}

#[inline]
fn is_tag_char(c: u8) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            b'-' | b'#'
                | b';'
                | b'/'
                | b'?'
                | b':'
                | b'@'
                | b'&'
                | b'='
                | b'+'
                | b'$'
                | b'_'
                | b'.'
                | b'!'
                | b'~'
                | b'*'
                | b'\''
                | b'('
                | b')'
        )
}

/// Index of the first `needle` in `hay[from..]` (JS indexOf(needle, from)), as an absolute index.
#[inline]
fn index_of(hay: &[u8], needle: u8, from: usize) -> Option<usize> {
    let tail = hay.get(from..)?;
    tail.iter().position(|&b| b == needle).map(|p| p + from)
}

const BLOCK_PLAIN_STOPS: [bool; 256] = plain_stops(false);
const FLOW_PLAIN_STOPS: [bool; 256] = plain_stops(true);

const fn plain_stops(in_flow: bool) -> [bool; 256] {
    let mut stops = [false; 256];
    stops[b':' as usize] = true;
    stops[b' ' as usize] = true;
    stops[b'\t' as usize] = true;
    stops[b'\r' as usize] = true;
    stops[b'\n' as usize] = true;
    stops[b',' as usize] = in_flow;
    stops[b'[' as usize] = in_flow;
    stops[b']' as usize] = in_flow;
    stops[b'{' as usize] = in_flow;
    stops[b'}' as usize] = in_flow;
    stops
}

fn indicator_type(ch: u8) -> Ty {
    match ch {
        b'-' => Ty::SeqItemInd,
        b'?' => Ty::ExplicitKeyInd,
        _ => Ty::MapValueInd,
    }
}

fn flow_delimiter_type(ch: u8) -> Ty {
    match ch {
        b'{' => Ty::FlowMapStart,
        b'}' => Ty::FlowMapEnd,
        b'[' => Ty::FlowSeqStart,
        _ => Ty::FlowSeqEnd,
    }
}

pub struct Lexer<'a, F: FnMut(Option<Ty>, &'a str)> {
    buf: &'a str,
    b: &'a [u8],
    emit: F,
    block_scalar_indent: isize,
    block_scalar_keep: bool,
    flow_key: bool,
    flow_level: usize,
    indent_next: isize,
    indent_value: isize,
    line_end: usize,
    next_line: usize,
    pos: usize,
}

impl<'a, F: FnMut(Option<Ty>, &'a str)> Lexer<'a, F> {
    pub fn new(buf: &'a str, emit: F) -> Self {
        Lexer {
            buf,
            b: buf.as_bytes(),
            emit,
            block_scalar_indent: -1,
            block_scalar_keep: false,
            flow_key: false,
            flow_level: 0,
            indent_next: 0,
            indent_value: 0,
            line_end: 0,
            next_line: 0,
            pos: 0,
        }
    }

    /// Lex the whole input, calling `emit` for each lexeme.
    pub fn lex(&mut self) {
        let mut next = State::Stream;
        while self.has_chars(1) {
            next = self.parse_next(next);
        }
    }

    #[inline]
    fn at(&self, i: usize) -> Option<u8> {
        self.b.get(i).copied()
    }
    #[inline]
    fn at_off(&self, i: isize) -> Option<u8> {
        if i < 0 { None } else { self.at(i as usize) }
    }
    #[inline]
    fn char_at(&self, n: usize) -> Option<u8> {
        self.at(self.pos + n)
    }
    /// JS `charAt(1)`: the UTF-16 unit after the current one. Differs from byte pos+1 when the current char is
    /// non-ASCII: a BMP char (2-3 bytes) is one unit, so the next unit is the byte after the whole char; an astral
    /// char (4 bytes) is two units, so the next unit is its low surrogate (non-empty: any non-ASCII byte works).
    fn second_unit(&self) -> Option<u8> {
        match self.at(self.pos) {
            Some(c) if c >= 0xF0 => Some(0xFF),
            Some(c) if c >= 0xE0 => self.at(self.pos + 3),
            Some(c) if c >= 0xC0 => self.at(self.pos + 2),
            _ => self.char_at(1),
        }
    }
    #[inline]
    fn has_chars(&self, n: usize) -> bool {
        self.pos + n <= self.b.len()
    }
    /// JS substr(pos, n) clamped to the buffer; slicing is on ASCII boundaries only (see module note).
    fn sub(&self, from: usize, to: usize) -> &'a str {
        let to = to.min(self.b.len());
        if from >= to {
            return "";
        }
        // from/to are char boundaries by the module note; fall back to "" if not (no panic).
        self.buf.get(from..to).unwrap_or("")
    }

    fn at_line_end(&self) -> bool {
        let mut i = self.pos;
        let mut ch = self.at(i);
        while ch == Some(b' ') || ch == Some(b'\t') {
            i += 1;
            ch = self.at(i);
        }
        match ch {
            None | Some(b'#' | b'\n') => true,
            Some(b'\r') => self.at(i + 1) == Some(b'\n'),
            _ => false,
        }
    }

    /// Returns the offset to continue the scalar from, or -1 if it ends here.
    fn continue_scalar(&self, offset: usize) -> isize {
        let mut ch = self.at(offset);
        if self.indent_next > 0 {
            let mut indent = 0usize;
            while ch == Some(b' ') {
                indent += 1;
                ch = self.at(indent + offset);
            }
            if ch == Some(b'\r') {
                let next = self.at(indent + offset + 1);
                if next == Some(b'\n') {
                    return (offset + indent + 1) as isize;
                }
            }
            return if ch == Some(b'\n') || indent as isize >= self.indent_next {
                (offset + indent) as isize
            } else {
                -1
            };
        }
        if ch == Some(b'-') || ch == Some(b'.') {
            let dt = self
                .b
                .get(offset..(offset + 3).min(self.b.len()))
                .unwrap_or(&[]);
            if (dt == b"---" || dt == b"...") && is_empty(self.at(offset + 3)) {
                return -1;
            }
        }
        offset as isize
    }

    /// The current line without CRLF/LF. JS substring swaps the ends at the LF of CRLF.
    fn get_line(&mut self) -> &'a [u8] {
        let pos = self.pos.min(self.b.len());
        if pos >= self.next_line {
            if let Some(lf) = self.buf.get(pos..).and_then(|tail| tail.find('\n')) {
                let lf = pos + lf;
                self.next_line = lf + 1;
                self.line_end = if lf > 0 && self.b[lf - 1] == b'\r' {
                    lf - 1
                } else {
                    lf
                };
            } else {
                self.next_line = self.b.len();
                self.line_end = self.b.len();
            }
        }
        &self.b[pos.min(self.line_end)..pos.max(self.line_end)]
    }

    fn peek3_marker(&self) -> Option<Ty> {
        match self.b.get(self.pos..self.pos + 3)? {
            b"---" => Some(Ty::DocStart),
            b"..." => Some(Ty::DocEnd),
            _ => None,
        }
    }

    fn parse_next(&mut self, next: State) -> State {
        match next {
            State::Stream => self.parse_stream(),
            State::Doc => self.parse_document(),
            State::Flow => self.parse_flow_collection(),
        }
    }

    fn parse_stream(&mut self) -> State {
        let mut lb = self.get_line();
        if let Some(tail) = lb.strip_prefix(BOM.as_bytes()) {
            self.push_count(BOM.len(), Ty::ByteOrderMark);
            lb = tail;
        }
        if lb.first() == Some(&b'%') {
            let mut dir_end = lb.len();
            let mut cs = index_of(lb, b'#', 0);
            while let Some(c) = cs {
                let ch = if c == 0 { None } else { lb.get(c - 1).copied() };
                if ch == Some(b' ') || ch == Some(b'\t') {
                    dir_end = c - 1;
                    break;
                }
                cs = index_of(lb, b'#', c + 1);
            }
            while dir_end > 0 {
                let ch = lb.get(dir_end - 1).copied();
                if ch == Some(b' ') || ch == Some(b'\t') {
                    dir_end -= 1;
                } else {
                    break;
                }
            }
            let n = self.push_count(dir_end, Ty::DirectiveLine) + self.push_spaces(true);
            self.push_raw_count(lb.len().saturating_sub(n)); // possible comment
            // JS calls `this.pushNewline()` here WITHOUT `yield*`: a no-op (the generator is never
            // run). The newline is emitted by the next "stream" step instead. Ported as a no-op.
            return State::Stream;
        }
        if self.at_line_end() {
            let sp = self.push_spaces(true);
            self.push_raw_count(lb.len().saturating_sub(sp));
            self.push_newline();
            return State::Stream;
        }
        (self.emit)(Some(Ty::DocMode), DOCUMENT);
        self.parse_line_start()
    }

    fn parse_line_start(&mut self) -> State {
        let ch = self.char_at(0);
        if (ch == Some(b'-') || ch == Some(b'.'))
            && let Some(ty) = self.peek3_marker()
            && is_empty(self.char_at(3))
        {
            self.push_count(3, ty);
            self.indent_value = 0;
            self.indent_next = 0;
            return if ty == Ty::DocStart {
                State::Doc
            } else {
                State::Stream
            };
        }
        self.indent_value = self.push_spaces(false) as isize;
        if self.indent_next > self.indent_value && !is_empty(self.second_unit()) {
            self.indent_next = self.indent_value;
        }
        self.parse_block_start()
    }

    fn parse_block_start(&mut self) -> State {
        // JS recurses (return yield* this.parseBlockStart()); a loop here so "- - - - ..." cannot overflow the stack.
        loop {
            let (ch0, ch1) = (self.char_at(0), self.char_at(1));
            if let Some(ch @ (b'-' | b'?' | b':')) = ch0
                && is_empty(ch1)
            {
                let n = self.push_count(1, indicator_type(ch)) + self.push_spaces(true);
                self.indent_next = self.indent_value + 1;
                self.indent_value += n as isize;
            } else {
                return State::Doc;
            }
        }
    }

    fn parse_document(&mut self) -> State {
        self.push_spaces(true);
        self.push_indicators();
        let ch = match self.char_at(0) {
            Some(b'\r') if self.char_at(1) == Some(b'\n') => None,
            // Match get_line's reversed CR slice if already at the LF of CRLF.
            Some(b'\n') => self
                .pos
                .checked_sub(1)
                .and_then(|i| self.at(i))
                .filter(|&b| b == b'\r'),
            ch => ch,
        };
        match ch {
            Some(b'#') | None => {
                if ch.is_some() {
                    let len = self.get_line().len();
                    self.push_count(len, Ty::Comment);
                }
                self.push_newline();
                self.parse_line_start()
            }
            Some(ch @ (b'{' | b'[')) => {
                self.push_count(1, flow_delimiter_type(ch));
                self.flow_key = false;
                self.flow_level = 1;
                State::Flow
            }
            Some(ch @ (b'}' | b']')) => {
                // this is an error
                self.push_count(1, flow_delimiter_type(ch));
                State::Doc
            }
            Some(b'*') => {
                self.push_until(Ty::Alias, is_not_anchor_char);
                State::Doc
            }
            Some(b'"' | b'\'') => self.parse_quoted_scalar(),
            Some(b'|' | b'>') => {
                let len = self.get_line().len();
                let n = self.parse_block_scalar_header() + self.push_spaces(true);
                self.push_raw_count(len.saturating_sub(n));
                self.push_newline();
                self.parse_block_scalar()
            }
            _ => self.parse_plain_scalar(),
        }
    }

    fn parse_flow_collection(&mut self) -> State {
        let mut indent: isize = -1;
        loop {
            let nl = self.push_newline();
            let mut sp;
            if nl > 0 {
                sp = self.push_spaces(false);
                indent = sp as isize;
                self.indent_value = indent;
            } else {
                sp = 0;
            }
            sp += self.push_spaces(true);
            if nl + sp == 0 {
                break;
            }
        }
        let lb = self.get_line();
        let marker = lb.starts_with(b"---") || lb.starts_with(b"...");
        if (indent != -1 && indent < self.indent_next && lb.first() != Some(&b'#'))
            || (indent == 0 && marker && is_empty(lb.get(3).copied()))
        {
            // Allowing for the terminal ] or } at the same (rather than greater) indent level as the
            // initial [ or { is technically invalid, but failing here would be surprising to users.
            let at_flow_end_marker = indent == self.indent_next - 1
                && self.flow_level == 1
                && matches!(lb.first(), Some(b']' | b'}'));
            if !at_flow_end_marker {
                // this is an error
                self.flow_level = 0;
                (self.emit)(Some(Ty::FlowErrorEnd), FLOW_END);
                return self.parse_line_start();
            }
        }
        let mut n = 0usize;
        while lb.get(n) == Some(&b',') {
            n += self.push_count(1, Ty::Comma);
            n += self.push_spaces(true);
            self.flow_key = false;
        }
        n += self.push_indicators();
        match lb.get(n).copied() {
            None => State::Flow,
            Some(b'#') => {
                self.push_count(lb.len() - n, Ty::Comment);
                State::Flow
            }
            Some(ch @ (b'{' | b'[')) => {
                self.push_count(1, flow_delimiter_type(ch));
                self.flow_key = false;
                self.flow_level += 1;
                State::Flow
            }
            Some(ch @ (b'}' | b']')) => {
                self.push_count(1, flow_delimiter_type(ch));
                self.flow_key = true;
                self.flow_level = self.flow_level.saturating_sub(1);
                if self.flow_level > 0 {
                    State::Flow
                } else {
                    State::Doc
                }
            }
            Some(b'*') => {
                self.push_until(Ty::Alias, is_not_anchor_char);
                State::Flow
            }
            Some(b'"' | b'\'') => {
                self.flow_key = true;
                self.parse_quoted_scalar()
            }
            Some(b':') => {
                let next = self.char_at(1);
                if self.flow_key || is_empty(next) || next == Some(b',') {
                    self.flow_key = false;
                    self.push_count(1, Ty::MapValueInd);
                    self.push_spaces(true);
                    return State::Flow;
                }
                self.flow_key = false;
                self.parse_plain_scalar()
            }
            _ => {
                self.flow_key = false;
                self.parse_plain_scalar()
            }
        }
    }

    fn parse_quoted_scalar(&mut self) -> State {
        let quote = self.char_at(0).unwrap_or(b'"');
        let mut end = index_of(self.b, quote, self.pos + 1).map_or(-1, |e| e as isize);
        if quote == b'\'' {
            while end != -1 && self.at_off(end + 1) == Some(b'\'') {
                end = index_of(self.b, b'\'', (end + 2) as usize).map_or(-1, |e| e as isize);
            }
        } else {
            // double-quote
            while end != -1 {
                let mut n = 0isize;
                while self.at_off(end - 1 - n) == Some(b'\\') {
                    n += 1;
                }
                if n % 2 == 0 {
                    break;
                }
                end = index_of(self.b, b'"', (end + 1) as usize).map_or(-1, |e| e as isize);
            }
        }
        // Only looking for newlines within the quotes. JS: qb = buffer.substring(0, end); with end == -1
        // that is substring(0, 0) == "" (so an unclosed quote never gets the unindent check).
        let qb_len = if end < 0 { 0 } else { end as usize };
        let qb = &self.b[..qb_len.min(self.b.len())];
        let mut nl = index_of(qb, b'\n', self.pos).map_or(-1, |e| e as isize);
        if nl != -1 {
            while nl != -1 {
                let cs = self.continue_scalar((nl + 1) as usize);
                if cs == -1 {
                    break;
                }
                nl = index_of(qb, b'\n', cs as usize).map_or(-1, |e| e as isize);
            }
            if nl != -1 {
                // this is an error caused by an unexpected unindent
                let back = if qb.get((nl - 1) as usize) == Some(&b'\r') {
                    2
                } else {
                    1
                };
                end = nl - back;
            }
        }
        if end == -1 {
            end = self.b.len() as isize;
        }
        let ty = if quote == b'\'' {
            Ty::SingleQuotedScalar
        } else {
            Ty::DoubleQuotedScalar
        };
        self.push_to_index((end + 1).max(0) as usize, ty);
        if self.flow_level > 0 {
            State::Flow
        } else {
            State::Doc
        }
    }

    fn parse_block_scalar_header(&mut self) -> usize {
        self.block_scalar_indent = -1;
        self.block_scalar_keep = false;
        let mut i = self.pos;
        loop {
            i += 1;
            let ch = self.at(i);
            match ch {
                Some(b'+') => self.block_scalar_keep = true,
                Some(c) if c > b'0' && c <= b'9' => {
                    self.block_scalar_indent = (c - b'0') as isize - 1;
                }
                Some(b'-') => {}
                _ => break,
            }
        }
        self.push_until(Ty::BlockScalarHeader, |ch| is_empty(ch) || ch == Some(b'#'))
    }

    fn parse_block_scalar(&mut self) -> State {
        let mut nl: isize = self.pos as isize - 1; // may be -1 if pos == 0
        let mut indent: isize = 0;
        let mut i = self.pos;
        while let Some(ch) = self.at(i) {
            match ch {
                b' ' => indent += 1,
                b'\n' => {
                    nl = i as isize;
                    indent = 0;
                }
                b'\r' => {
                    if self.at(i + 1) != Some(b'\n') {
                        break;
                    }
                }
                _ => break,
            }
            i += 1;
        }
        if indent >= self.indent_next {
            if self.block_scalar_indent == -1 {
                self.indent_next = indent;
            } else {
                self.indent_next = self.block_scalar_indent
                    + if self.indent_next == 0 {
                        1
                    } else {
                        self.indent_next
                    };
            }
            loop {
                let cs = self.continue_scalar((nl + 1) as usize);
                if cs == -1 {
                    break;
                }
                nl = index_of(self.b, b'\n', cs as usize).map_or(-1, |e| e as isize);
                if nl == -1 {
                    break;
                }
            }
            if nl == -1 {
                nl = self.b.len() as isize;
            }
        }
        // Trailing insufficiently indented tabs are invalid.
        // To catch that during parsing, we include them in the block scalar value.
        let mut i = nl + 1;
        let mut ch = self.at_off(i);
        while ch == Some(b' ') {
            i += 1;
            ch = self.at_off(i);
        }
        if ch == Some(b'\t') {
            while matches!(ch, Some(b'\t' | b' ' | b'\r' | b'\n')) {
                i += 1;
                ch = self.at_off(i);
            }
            nl = i - 1;
        } else if !self.block_scalar_keep {
            loop {
                let mut i = nl - 1;
                let mut ch = self.at_off(i);
                if ch == Some(b'\r') {
                    i -= 1;
                    ch = self.at_off(i);
                }
                let last_char = i; // Drop the line if last char not more indented
                while ch == Some(b' ') {
                    i -= 1;
                    ch = self.at_off(i);
                }
                if ch == Some(b'\n') && i >= self.pos as isize && i + 1 + indent > last_char {
                    nl = i;
                } else {
                    break;
                }
            }
        }
        self.push_to_index((nl + 1).max(0) as usize, Ty::Scalar);
        self.parse_line_start()
    }

    fn parse_plain_scalar(&mut self) -> State {
        let in_flow = self.flow_level > 0;
        let stops = if in_flow {
            &FLOW_PLAIN_STOPS
        } else {
            &BLOCK_PLAIN_STOPS
        };
        let mut end = self.pos;
        let mut i = self.pos;
        while i < self.b.len() {
            let tail = &self.b[i..];
            let Some((run, &ch)) = tail
                .iter()
                .enumerate()
                .find(|&(_, &b)| stops[usize::from(b)])
            else {
                end = self.b.len();
                break;
            };
            i += run;
            if run > 0 {
                end = i;
            }
            match ch {
                b':' => {
                    let next = self.at(i + 1);
                    if is_empty(next) || (in_flow && is_flow_ind(next)) {
                        break;
                    }
                    end = i + 1;
                }
                ch @ (b' ' | b'\t' | b'\r' | b'\n') => {
                    let mut ch = ch;
                    let mut next = self.at(i + 1);
                    if ch == b'\r' {
                        if next == Some(b'\n') {
                            i += 1;
                            ch = b'\n';
                            next = self.at(i + 1);
                        } else {
                            end = i + 1;
                        }
                    }
                    if next == Some(b'#') || (in_flow && is_flow_ind(next)) {
                        break;
                    }
                    if ch == b'\n' {
                        let cs = self.continue_scalar(i + 1);
                        if cs == -1 {
                            break;
                        }
                        // Revisit the final indentation byte to handle an indented comment.
                        i = i.max((cs as usize).saturating_sub(2));
                    }
                }
                _ => break, // flow delimiter
            }
            i += 1;
        }
        self.push_to_index(end, Ty::Scalar);
        if in_flow { State::Flow } else { State::Doc }
    }

    fn push_count(&mut self, n: usize, ty: Ty) -> usize {
        if n > 0 {
            let source = self.sub(self.pos, self.pos + n);
            (self.emit)(Some(ty), source);
            self.pos += n;
        }
        n
    }

    // A malformed line can leave an arbitrary suffix (e.g. after a block scalar header and lone CR).
    fn push_raw_count(&mut self, n: usize) {
        if n > 0 {
            let source = self.sub(self.pos, self.pos + n);
            (self.emit)(token_type(source), source);
            self.pos += n;
        }
    }

    fn push_to_index(&mut self, i: usize, ty: Ty) -> usize {
        let source = self.sub(self.pos, i);
        if !source.is_empty() || ty == Ty::Scalar {
            (self.emit)(Some(ty), source);
            self.pos += source.len();
        }
        source.len()
    }

    fn push_indicators(&mut self) -> usize {
        let mut total = 0;
        loop {
            match self.char_at(0) {
                Some(b'!') => {
                    total += self.push_tag();
                    total += self.push_spaces(true);
                }
                Some(b'&') => {
                    total += self.push_until(Ty::Anchor, is_not_anchor_char);
                    total += self.push_spaces(true);
                }
                Some(ch @ (b'-' | b'?' | b':')) => {
                    let in_flow = self.flow_level > 0;
                    let ch1 = self.char_at(1);
                    if is_empty(ch1) || (in_flow && is_flow_ind(ch1)) {
                        if !in_flow {
                            self.indent_next = self.indent_value + 1;
                        } else if self.flow_key {
                            self.flow_key = false;
                        }
                        total += self.push_count(1, indicator_type(ch));
                        total += self.push_spaces(true);
                    } else {
                        return total;
                    }
                }
                _ => return total,
            }
        }
    }

    fn push_tag(&mut self) -> usize {
        if self.char_at(1) == Some(b'<') {
            let mut i = self.pos + 2;
            let mut ch = self.at(i);
            while !is_empty(ch) && ch != Some(b'>') {
                i += 1;
                ch = self.at(i);
            }
            self.push_to_index(if ch == Some(b'>') { i + 1 } else { i }, Ty::Tag)
        } else {
            let mut i = self.pos + 1;
            while let Some(c) = self.at(i) {
                if is_tag_char(c) {
                    i += 1;
                } else if c == b'%'
                    && self.at(i + 1).is_some_and(|d| d.is_ascii_hexdigit())
                    && self.at(i + 2).is_some_and(|d| d.is_ascii_hexdigit())
                {
                    i += 3;
                } else {
                    break;
                }
            }
            self.push_to_index(i, Ty::Tag)
        }
    }

    fn push_newline(&mut self) -> usize {
        match self.at(self.pos) {
            Some(b'\n') => self.push_count(1, Ty::Newline),
            Some(b'\r') if self.char_at(1) == Some(b'\n') => self.push_count(2, Ty::Newline),
            _ => 0,
        }
    }

    fn push_spaces(&mut self, allow_tabs: bool) -> usize {
        let n = self
            .b
            .get(self.pos..)
            .unwrap_or_default()
            .iter()
            .take_while(|&&b| b == b' ' || (allow_tabs && b == b'\t'))
            .count();
        self.push_count(n, Ty::Space)
    }

    fn push_until(&mut self, ty: Ty, test: impl Fn(Option<u8>) -> bool) -> usize {
        let mut i = self.pos;
        while !test(self.at(i)) {
            i += 1;
        }
        self.push_to_index(i, ty)
    }
}
