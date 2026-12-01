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

pub struct Lexer<'a, F: FnMut(&'a str)> {
    buf: &'a str,
    b: &'a [u8],
    emit: F,
    block_scalar_indent: isize,
    block_scalar_keep: bool,
    flow_key: bool,
    flow_level: usize,
    indent_next: isize,
    indent_value: isize,
    /// None = null, Some(-1) = no newline left, Some(n) = cached position of the next "\n"
    line_end_pos: Option<isize>,
    pos: usize,
}

impl<'a, F: FnMut(&'a str)> Lexer<'a, F> {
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
            line_end_pos: None,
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

    /// The current line without its "\r\n" / "\n" (JS getLine, atEnd = true). Returns (start, end) like
    /// JS substring (which swaps its arguments when end < start).
    fn get_line(&mut self) -> &'a str {
        let mut end = self.line_end_pos;
        let stale = match end {
            None => true,
            Some(e) => e != -1 && (e as usize) < self.pos,
        };
        if stale {
            let e = match index_of(self.b, b'\n', self.pos) {
                Some(p) => p as isize,
                None => -1,
            };
            self.line_end_pos = Some(e);
            end = Some(e);
        }
        let mut e = end.unwrap_or(-1);
        if e == -1 {
            return self.sub(self.pos, self.b.len());
        }
        if self.at_off(e - 1) == Some(b'\r') {
            e -= 1;
        }
        let e = e.max(0) as usize;
        let (a, z) = if e < self.pos {
            (e, self.pos)
        } else {
            (self.pos, e)
        };
        self.sub(a, z)
    }

    fn peek3_is_marker(&self) -> Option<&'static str> {
        let s = self.b.get(self.pos..(self.pos + 3).min(self.b.len()))?;
        if s == b"---" {
            Some("---")
        } else if s == b"..." {
            Some("...")
        } else {
            None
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
        let mut line = self.get_line();
        if line.starts_with(BOM) {
            self.push_count(BOM.len());
            line = &line[BOM.len()..];
        }
        let lb = line.as_bytes();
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
            let n = self.push_count(dir_end) + self.push_spaces(true);
            self.push_count(lb.len().saturating_sub(n)); // possible comment
            // JS calls `this.pushNewline()` here WITHOUT `yield*`: a no-op (the generator is never
            // run). The newline is emitted by the next "stream" step instead. Ported as a no-op.
            return State::Stream;
        }
        if self.at_line_end() {
            let sp = self.push_spaces(true);
            self.push_count(lb.len().saturating_sub(sp));
            self.push_newline();
            return State::Stream;
        }
        (self.emit)(DOCUMENT);
        self.parse_line_start()
    }

    fn parse_line_start(&mut self) -> State {
        let ch = self.char_at(0);
        if (ch == Some(b'-') || ch == Some(b'.'))
            && let Some(s) = self.peek3_is_marker()
            && is_empty(self.char_at(3))
        {
            self.push_count(3);
            self.indent_value = 0;
            self.indent_next = 0;
            return if s == "---" {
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
            if matches!(ch0, Some(b'-' | b'?' | b':')) && is_empty(ch1) {
                let n = self.push_count(1) + self.push_spaces(true);
                self.indent_next = self.indent_value + 1;
                self.indent_value += n as isize;
            } else {
                return State::Doc;
            }
        }
    }

    fn parse_document(&mut self) -> State {
        self.push_spaces(true);
        let line = self.get_line();
        let lb = line.as_bytes();
        let mut n = self.push_indicators();
        match lb.get(n).copied() {
            Some(b'#') | None => {
                if lb.get(n).is_some() {
                    self.push_count(lb.len() - n);
                }
                self.push_newline();
                self.parse_line_start()
            }
            Some(b'{' | b'[') => {
                self.push_count(1);
                self.flow_key = false;
                self.flow_level = 1;
                State::Flow
            }
            Some(b'}' | b']') => {
                // this is an error
                self.push_count(1);
                State::Doc
            }
            Some(b'*') => {
                self.push_until(is_not_anchor_char);
                State::Doc
            }
            Some(b'"' | b'\'') => self.parse_quoted_scalar(),
            Some(b'|' | b'>') => {
                n += self.parse_block_scalar_header();
                n += self.push_spaces(true);
                self.push_count(lb.len().saturating_sub(n));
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
        let line = self.get_line();
        let lb = line.as_bytes();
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
                (self.emit)(FLOW_END);
                return self.parse_line_start();
            }
        }
        let mut n = 0usize;
        while lb.get(n) == Some(&b',') {
            n += self.push_count(1);
            n += self.push_spaces(true);
            self.flow_key = false;
        }
        n += self.push_indicators();
        match lb.get(n).copied() {
            None => State::Flow,
            Some(b'#') => {
                self.push_count(lb.len() - n);
                State::Flow
            }
            Some(b'{' | b'[') => {
                self.push_count(1);
                self.flow_key = false;
                self.flow_level += 1;
                State::Flow
            }
            Some(b'}' | b']') => {
                self.push_count(1);
                self.flow_key = true;
                self.flow_level = self.flow_level.saturating_sub(1);
                if self.flow_level > 0 {
                    State::Flow
                } else {
                    State::Doc
                }
            }
            Some(b'*') => {
                self.push_until(is_not_anchor_char);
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
                    self.push_count(1);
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
        self.push_to_index((end + 1).max(0) as usize, false);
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
        self.push_until(|ch| is_empty(ch) || ch == Some(b'#'))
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
        (self.emit)(SCALAR);
        self.push_to_index((nl + 1).max(0) as usize, true);
        self.parse_line_start()
    }

    fn parse_plain_scalar(&mut self) -> State {
        let in_flow = self.flow_level > 0;
        let mut end = self.pos as isize - 1;
        let mut i = self.pos as isize - 1;
        loop {
            i += 1;
            let Some(ch) = self.at_off(i) else { break };
            if ch == b':' {
                let next = self.at_off(i + 1);
                if is_empty(next) || (in_flow && is_flow_ind(next)) {
                    break;
                }
                end = i;
            } else if is_empty(Some(ch)) {
                let mut ch = ch;
                let mut next = self.at_off(i + 1);
                if ch == b'\r' {
                    if next == Some(b'\n') {
                        i += 1;
                        ch = b'\n';
                        next = self.at_off(i + 1);
                    } else {
                        end = i;
                    }
                }
                if next == Some(b'#') || (in_flow && is_flow_ind(next)) {
                    break;
                }
                if ch == b'\n' {
                    let cs = self.continue_scalar((i + 1) as usize);
                    if cs == -1 {
                        break;
                    }
                    i = i.max(cs - 2); // to advance, but still account for ' #'
                }
            } else {
                if in_flow && is_flow_ind(Some(ch)) {
                    break;
                }
                end = i;
            }
        }
        (self.emit)(SCALAR);
        self.push_to_index((end + 1).max(0) as usize, true);
        if in_flow { State::Flow } else { State::Doc }
    }

    fn push_count(&mut self, n: usize) -> usize {
        if n > 0 {
            // JS: yield buffer.substr(pos, n); pos += n; return n  (n may exceed the buffer in JS: clamped
            // there for the yielded text but not for pos. Cannot happen for in-range counts.)
            let s = self.sub(self.pos, self.pos + n);
            (self.emit)(s);
            self.pos += n;
            return n;
        }
        0
    }

    fn push_to_index(&mut self, i: usize, allow_empty: bool) -> usize {
        let s = self.sub(self.pos, i);
        if s.is_empty() {
            if allow_empty {
                (self.emit)("");
            }
            0
        } else {
            (self.emit)(s);
            self.pos += s.len();
            s.len()
        }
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
                    total += self.push_until(is_not_anchor_char);
                    total += self.push_spaces(true);
                }
                Some(b'-' | b'?' | b':') => {
                    let in_flow = self.flow_level > 0;
                    let ch1 = self.char_at(1);
                    if is_empty(ch1) || (in_flow && is_flow_ind(ch1)) {
                        if !in_flow {
                            self.indent_next = self.indent_value + 1;
                        } else if self.flow_key {
                            self.flow_key = false;
                        }
                        total += self.push_count(1);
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
            self.push_to_index(if ch == Some(b'>') { i + 1 } else { i }, false)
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
            self.push_to_index(i, false)
        }
    }

    fn push_newline(&mut self) -> usize {
        match self.at(self.pos) {
            Some(b'\n') => self.push_count(1),
            Some(b'\r') if self.char_at(1) == Some(b'\n') => self.push_count(2),
            _ => 0,
        }
    }

    fn push_spaces(&mut self, allow_tabs: bool) -> usize {
        let mut i = self.pos;
        while let Some(c) = self.at(i) {
            if c == b' ' || (allow_tabs && c == b'\t') {
                i += 1;
            } else {
                break;
            }
        }
        let n = i - self.pos;
        if n > 0 {
            let s = self.sub(self.pos, i);
            (self.emit)(s);
            self.pos = i;
        }
        n
    }

    fn push_until(&mut self, test: impl Fn(Option<u8>) -> bool) -> usize {
        let mut i = self.pos;
        while !test(self.at(i)) {
            i += 1;
        }
        self.push_to_index(i, false)
    }
}
