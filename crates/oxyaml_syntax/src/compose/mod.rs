//! The composer: port of eemeli/yaml 2.8.3 `src/compose/*.js`, one module per upstream file. It turns the CST of
//! [`crate::cst`] into [`YamlDocument`](crate::doc::YamlDocument)s with the errors and warnings upstream reports.
//!
//! JS exceptions the composer can hit (a `RangeError` from `String.fromCodePoint`, a `TypeError` on `undefined`,
//! a stack overflow) are [`Thrown`] values that propagate with `?` to the `try/catch` of `composeNode`, like upstream.

// The resolvers follow upstream function by function, with JS's 1-based and signed arithmetic as usize/isize
// (buffers are far below isize::MAX), and keep upstream's long functions diffable against the original.
#![allow(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::similar_names,
    clippy::wildcard_imports,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::needless_pass_by_value,
    // upstream nests its ifs; keeping them nested keeps the port line-by-line comparable
    clippy::collapsible_if,
    clippy::items_after_statements,
    clippy::single_match_else,
    clippy::match_same_arms
)]

mod compose_collection;
mod compose_doc;
mod compose_node;
mod compose_scalar;
mod composer;
mod resolve_block_map;
mod resolve_block_scalar;
mod resolve_block_seq;
mod resolve_end;
mod resolve_flow_collection;
mod resolve_flow_scalar;
mod resolve_props;
mod util_contains_newline;
mod util_empty_scalar_position;
mod util_flow_indent_check;
mod util_map_includes;

use crate::cst::{self, Tok};
use crate::doc::{Directives, YamlDocument};
use crate::errors::{ErrorCode, YamlError};
use crate::js::char_len_at;
use crate::nodes::text_size;
use crate::schema::Schema;
use crate::{ComposerOptions, ParseOptions};
use text_size::TextRange;

/// Nesting depth of collections beyond which a document gets a `RESOURCE_EXHAUSTION` error instead of recursing.
/// Upstream relies on the JS stack overflowing instead, which in yls happens between 500 and 1500 levels
/// depending on the shape (tools/syntax-diff/README.md), so 500 composes everything the oracle composes cleanly.
pub const MAX_DEPTH: usize = 500;

/// Documents nested deeper than this (in the CST) are composed on a thread with a big stack: a debug build
/// needs about 20 KiB of stack per level, so `MAX_DEPTH` levels would not fit the 2 MiB of a test thread.
pub(crate) const INLINE_DEPTH: usize = 48;
const DEEP_STACK: usize = 96 << 20;

/// The composer settings for the LSP and source-token consumers.
#[derive(Clone, Copy)]
pub(crate) struct Profile<'a> {
    settings: &'a ParseOptions,
    options: ComposerOptions,
    yls: bool,
}

/// Compose the CST with eemeli/yaml's schema and pass both trees to a source-token consumer.
///
/// The CST borrows an arena scoped to the callback. Deep inputs are parsed, composed and consumed
/// on a larger stack, with the same nesting limit as the language-server parse.
///
/// # Errors
/// Returns an error if the worker needed for a deep document cannot be started.
pub fn with_composed_cst<R: Send>(
    text: &str,
    options: ComposerOptions,
    consume: impl FnOnce(cst::ParseResult<'_>, Vec<YamlDocument>) -> R + Send,
) -> std::io::Result<R> {
    let settings = ParseOptions::default();
    let profile = Profile {
        settings: &settings,
        options,
        yls: false,
    };
    let bump = bumpalo::Bump::new();
    let (parsed, depth_bound) = cst::parse_with_depth(text, true, &bump);
    if fits_inline(&parsed.tokens, depth_bound) {
        return Ok(consume_composed_cst(text, parsed, profile, consume));
    }
    drop(parsed);
    drop(bump);
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name("oxyaml-compose-cst".to_owned())
            .stack_size(DEEP_STACK)
            .spawn_scoped(scope, move || {
                let bump = bumpalo::Bump::new();
                consume_composed_cst(text, cst::parse(text, true, &bump), profile, consume)
            })?;
        match worker.join() {
            Ok(result) => Ok(result),
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}

fn consume_composed_cst<'t, R>(
    text: &'t str,
    parsed: cst::ParseResult<'t>,
    profile: Profile<'_>,
    consume: impl FnOnce(cst::ParseResult<'_>, Vec<YamlDocument>) -> R,
) -> R {
    let documents = composer::compose(text, &parsed.tokens, true, text.len(), profile, MAX_DEPTH);
    consume(parsed, documents)
}

/// `new Composer(options).compose(tokens, forceDoc, endOffset)` with the nesting limit.
///
/// The CST lives in a single-threaded arena and cannot cross threads, so a deeply nested document is parsed
/// again inside the big-stack thread (rare; ordinary files compose inline from `tokens`).
pub(crate) fn compose<'t>(
    text: &'t str,
    count_lines: bool,
    tokens: &[cst::Node<'t>],
    depth_bound: Option<usize>,
    settings: &ParseOptions,
) -> Vec<YamlDocument> {
    let options = Profile {
        settings,
        options: ComposerOptions {
            strict: false,
            ..ComposerOptions::default()
        },
        yls: true,
    };
    if fits_inline(tokens, depth_bound) {
        return composer::compose(text, tokens, true, text.len(), options, MAX_DEPTH);
    }
    std::thread::scope(|s| {
        let spawned = std::thread::Builder::new()
            .name("oxyaml-compose".to_owned())
            .stack_size(DEEP_STACK)
            .spawn_scoped(s, || {
                let bump = bumpalo::Bump::new();
                let again = cst::parse(text, count_lines, &bump);
                composer::compose(text, &again.tokens, true, text.len(), options, MAX_DEPTH)
            });
        match spawned {
            Ok(handle) => handle
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
            // no thread to be had: stay within the stack we are on
            Err(_) => composer::compose(text, tokens, true, text.len(), options, INLINE_DEPTH),
        }
    })
}

fn fits_inline(tokens: &[cst::Node<'_>], depth_bound: Option<usize>) -> bool {
    depth_bound.is_some_and(|depth| depth <= INLINE_DEPTH) || cst_depth(tokens) <= INLINE_DEPTH
}

/// The deepest nesting of collections in the CST (iterative: the CST can be far deeper than the stack).
fn cst_depth(tokens: &[cst::Node<'_>]) -> usize {
    let mut max = 0;
    let mut work: Vec<(&cst::Node<'_>, usize)> = tokens.iter().map(|t| (t, 0)).collect();
    while let Some((node, depth)) = work.pop() {
        let (depth, items) = match node {
            cst::Node::Document(d) => {
                work.extend(d.value.as_deref().map(|v| (v, depth)));
                continue;
            }
            cst::Node::BlockMap(c) | cst::Node::BlockSeq(c) => (depth + 1, &c.items),
            cst::Node::Flow(f) => (depth + 1, &f.items),
            _ => continue,
        };
        max = max.max(depth);
        for it in items {
            work.extend(key_node(it).map(|k| (k, depth)));
            work.extend(it.value.as_deref().map(|v| (v, depth)));
        }
    }
    max
}

/// A JS exception in flight (its `message`).
pub(crate) struct Thrown(pub String);
pub(crate) type Res<T> = Result<T, Thrown>;

/// Where an error points: what upstream's `getErrorPos` makes of its first argument.
#[derive(Clone, Copy)]
pub(crate) enum Pos {
    /// A number `n` (or a token without a string `source`): `[n, n + 1]` in UTF-16, i.e. one character in bytes.
    At(usize),
    /// A token with a string `source`, or an array: `[start, end]`.
    Span(usize, usize),
    /// A token whose `offset + source.length` is not where its source ends (a block scalar: its `offset` is the
    /// header's and its `source` is the body only): the start and the length in UTF-16 units.
    Units(usize, usize),
}

impl Pos {
    pub(crate) fn tok(t: &Tok<'_>) -> Pos {
        Pos::Span(t.offset, t.offset + t.source.len())
    }
    /// A CST node: `[offset, offset + source.length]` when it has a string `source`, else `[offset, offset + 1]`.
    pub(crate) fn node(n: &cst::Node<'_>) -> Pos {
        match node_source_len(n) {
            Some(len) if matches!(n, cst::Node::BlockScalar(_)) => {
                Pos::Units(node_offset(n), node_units(n, len))
            }
            Some(len) => Pos::Span(node_offset(n), node_offset(n) + len),
            None => Pos::At(node_offset(n)),
        }
    }
}

/// The `key` of a CST item as a node (`null` and absent keys are both falsy upstream).
pub(crate) fn key_node<'a, 'b>(it: &'b cst::Item<'a>) -> Option<&'b cst::Node<'a>> {
    match &it.key {
        cst::Key::Node(n) => Some(&**n),
        _ => None,
    }
}

/// `token.offset`
pub(crate) fn node_offset(n: &cst::Node<'_>) -> usize {
    match n {
        cst::Node::Source(t) => t.offset,
        cst::Node::Directive { offset, .. } | cst::Node::Error { offset, .. } => *offset,
        cst::Node::Document(d) => d.offset,
        cst::Node::DocEnd(d) => d.offset,
        cst::Node::Scalar(s) => s.offset,
        cst::Node::BlockScalar(b) => b.offset,
        cst::Node::BlockMap(c) | cst::Node::BlockSeq(c) => c.offset,
        cst::Node::Flow(f) => f.offset,
    }
}

/// `token.source.length` in UTF-16 units.
fn node_units(n: &cst::Node<'_>, bytes: usize) -> usize {
    match n {
        cst::Node::BlockScalar(b) if bytes != 0 => b.source.encode_utf16().count(),
        _ => bytes,
    }
}

/// `token.source.length` when `token.source` is a string.
pub(crate) fn node_source_len(n: &cst::Node<'_>) -> Option<usize> {
    match n {
        cst::Node::Source(t) => Some(t.source.len()),
        cst::Node::Directive { source, .. } | cst::Node::Error { source, .. } => Some(source.len()),
        cst::Node::DocEnd(d) => Some(d.source.len()),
        cst::Node::Scalar(s) => Some(s.source.len()),
        cst::Node::BlockScalar(b) => Some(b.source.len()),
        cst::Node::Document(_)
        | cst::Node::BlockMap(_)
        | cst::Node::BlockSeq(_)
        | cst::Node::Flow(_) => None,
    }
}

/// `token.type`
pub(crate) fn node_type(n: &cst::Node<'_>) -> &'static str {
    match n {
        cst::Node::Source(t) => t.ty.as_str(),
        cst::Node::Directive { .. } => "directive",
        cst::Node::Error { .. } => "error",
        cst::Node::Document(_) => "document",
        cst::Node::DocEnd(_) => "doc-end",
        cst::Node::Scalar(s) => s.ty.as_str(),
        cst::Node::BlockScalar(_) => "block-scalar",
        cst::Node::BlockMap(_) => "block-map",
        cst::Node::BlockSeq(_) => "block-seq",
        cst::Node::Flow(_) => "flow-collection",
    }
}

/// The composer's `onError` callback target: errors and warnings in the order upstream reports them.
pub(crate) struct Sink<'t> {
    text: &'t str,
    pub errors: Vec<YamlError>,
    pub warnings: Vec<YamlError>,
}

impl<'t> Sink<'t> {
    pub(crate) fn new(text: &'t str) -> Self {
        Sink {
            text,
            errors: Vec::new(),
            warnings: Vec::new(),
        }
    }

    /// `new YAMLParseError(getErrorPos(source), code, message)`
    pub(crate) fn build(&self, pos: Pos, code: ErrorCode, message: impl Into<String>) -> YamlError {
        let (start, end) = match pos {
            Pos::At(n) => (n, n + char_len_at(self.text, n)),
            Pos::Span(s, e) => (s, e),
            Pos::Units(s, units) => (s, crate::js::advance_units(self.text, s, units)),
        };
        YamlError {
            code,
            message: message.into(),
            range: TextRange::new(text_size(start), text_size(end.max(start))),
        }
    }

    /// `offset + source.length` with `source.length` in UTF-16 units (see [`advance_units`]).
    pub(crate) fn advance(&self, offset: usize, source: &str) -> usize {
        if source.is_ascii() {
            offset + source.len()
        } else {
            crate::js::advance_units(self.text, offset, source.encode_utf16().count())
        }
    }

    /// The implicit-key limit is measured in JavaScript string units.
    pub(crate) fn text(&self) -> &'t str {
        self.text
    }

    pub(crate) fn exceeds_key_length(&self, start: usize, end: usize) -> bool {
        end.saturating_sub(start) > 1024
            && self
                .text
                .get(start..end)
                .is_some_and(|key| key.encode_utf16().count() > 1024)
    }

    /// `onError(source, code, message, warning)`.
    pub(crate) fn report(
        &mut self,
        pos: Pos,
        code: ErrorCode,
        message: impl Into<String>,
        warning: bool,
    ) {
        let e = self.build(pos, code, message);
        if warning {
            self.warnings.push(e);
        } else {
            self.errors.push(e);
        }
    }

    pub(crate) fn error(&mut self, pos: Pos, code: ErrorCode, message: impl Into<String>) {
        self.report(pos, code, message, false);
    }
}

/// `ctx` of the compose functions.
pub(crate) struct Ctx {
    pub at_key: bool,
    pub at_root: bool,
    pub directives: Directives,
    pub schema: Schema,
    pub options: ComposerOptions,
    pub keep_scalar_source: bool,
    /// Collections being composed, and the most the stack allows (see [`MAX_DEPTH`]).
    pub depth: usize,
    pub max_depth: usize,
}
