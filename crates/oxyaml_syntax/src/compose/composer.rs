//! Port of `compose/composer.js` (`Composer`), driven the way yaml-language-server drives it:
//! `composer.compose(tokens, true, text.length)`.

use super::compose_doc::compose_doc;
use super::resolve_end::resolve_end;
use super::{Pos, Profile, Sink};
use crate::cst;
use crate::doc::{Directives, YamlDocument};
use crate::errors::{self, ErrorCode};
use crate::nodes::{Node, NodeKind, NodeRange, text_size};

/// `parsePrelude(prelude)`: the comment text before a document and whether an empty line precedes the node.
fn parse_prelude(prelude: &[&str]) -> (String, bool) {
    let mut comment = String::new();
    let mut at_comment = false;
    let mut after_empty_line = false;
    let mut i = 0;
    while i < prelude.len() {
        let source = prelude[i];
        match source.chars().next() {
            Some('#') => {
                if !comment.is_empty() {
                    comment.push_str(if after_empty_line { "\n\n" } else { "\n" });
                }
                let body = &source[1..];
                comment.push_str(if body.is_empty() { " " } else { body });
                at_comment = true;
                after_empty_line = false;
            }
            Some('%') => {
                if prelude.get(i + 1).and_then(|s| s.chars().next()) != Some('#') {
                    i += 1;
                }
                at_comment = false;
            }
            _ => {
                // This may be wrong after doc-end, but in that case it doesn't matter
                if !at_comment {
                    after_empty_line = true;
                }
                at_comment = false;
            }
        }
        i += 1;
    }
    (comment, after_empty_line)
}

struct Composer<'t, 'o> {
    options: Profile<'o>,
    max_depth: usize,
    directives: Directives,
    prelude: Vec<&'t str>,
    sink: Sink<'t>,
    at_directives: bool,
    doc: Option<YamlDocument>,
    out: Vec<YamlDocument>,
}

/// `new Composer(options).compose(tokens, forceDoc, endOffset)`.
pub(crate) fn compose<'t>(
    text: &'t str,
    tokens: &[cst::Node<'t>],
    force_doc: bool,
    end_offset: usize,
    options: Profile<'_>,
    max_depth: usize,
) -> Vec<YamlDocument> {
    let mut c = Composer {
        options,
        max_depth,
        directives: Directives::new(options.settings.version),
        prelude: Vec::new(),
        sink: Sink::new(text),
        at_directives: false,
        doc: None,
        out: Vec::new(),
    };
    for token in tokens {
        c.next(token);
    }
    c.end(force_doc, end_offset);
    c.out
}

impl<'t> Composer<'t, '_> {
    fn decorate(&mut self, doc: &mut YamlDocument, after_doc: bool) {
        let (comment, after_empty_line) = parse_prelude(&self.prelude);
        if !comment.is_empty() {
            if after_doc {
                doc.comment = Some(match doc.comment.take() {
                    Some(c) => format!("{c}\n{comment}"),
                    None => comment,
                });
            } else if after_empty_line || doc.directives.doc_start || doc.contents.is_none() {
                doc.comment_before = Some(comment);
            } else if let Some(dc) = doc.contents.as_mut() {
                let prepend = |n: &mut Node, comment: &str| {
                    n.comment_before = Some(match n.comment_before.take() {
                        Some(cb) => format!("{comment}\n{cb}"),
                        None => comment.to_owned(),
                    });
                };
                let handled = match &mut dc.kind {
                    NodeKind::Map(m) if !m.flow && !m.items.is_empty() => {
                        prepend(&mut m.items[0].key, &comment);
                        true
                    }
                    NodeKind::Seq(s) if !s.flow && !s.items.is_empty() => {
                        prepend(&mut s.items[0], &comment);
                        true
                    }
                    _ => false,
                };
                if !handled {
                    prepend(dc, &comment);
                }
            }
        }
        if after_doc {
            doc.errors.append(&mut self.sink.errors);
            doc.warnings.append(&mut self.sink.warnings);
        } else {
            doc.errors = std::mem::take(&mut self.sink.errors);
            doc.warnings = std::mem::take(&mut self.sink.warnings);
        }
        self.prelude.clear();
    }

    fn next(&mut self, token: &cst::Node<'t>) {
        match token {
            cst::Node::Directive { offset, source } => {
                let (offset, len) = (*offset, source.len());
                let sink = &mut self.sink;
                self.directives.add(source, &mut |rel, message, warning| {
                    sink.report(
                        Pos::Span(offset + rel, offset + len),
                        ErrorCode::BadDirective,
                        message,
                        warning,
                    );
                });
                self.prelude.push(source);
                self.at_directives = true;
            }
            cst::Node::Document(d) => {
                let mut doc = compose_doc(
                    self.options,
                    &mut self.directives,
                    d,
                    &mut self.sink,
                    self.max_depth,
                );
                if self.at_directives && !doc.directives.doc_start {
                    self.sink.error(
                        Pos::node(token),
                        ErrorCode::MissingChar,
                        errors::MISSING_DOC_START,
                    );
                }
                self.decorate(&mut doc, false);
                if let Some(prev) = self.doc.take() {
                    self.out.push(prev);
                }
                self.doc = Some(doc);
                self.at_directives = false;
            }
            cst::Node::Source(t) => match t.ty {
                cst::Ty::ByteOrderMark | cst::Ty::Space => {}
                cst::Ty::Comment | cst::Ty::Newline => self.prelude.push(t.source),
                ty => self.sink.error(
                    Pos::tok(t),
                    ErrorCode::UnexpectedToken,
                    errors::unsupported_stream_token(ty.as_str()),
                ),
            },
            cst::Node::Error {
                message, source, ..
            } => {
                let msg = errors::error_token(message, source);
                let pos = Pos::node(token);
                // pushed to the document when one is open and no directives are pending
                if self.at_directives || self.doc.is_none() {
                    self.sink.error(pos, ErrorCode::UnexpectedToken, msg);
                } else {
                    let e = self.sink.build(pos, ErrorCode::UnexpectedToken, msg);
                    if let Some(doc) = self.doc.as_mut() {
                        doc.errors.push(e);
                    }
                }
            }
            cst::Node::DocEnd(d) => {
                let Some(mut doc) = self.doc.take() else {
                    self.sink.error(
                        Pos::node(token),
                        ErrorCode::UnexpectedToken,
                        errors::DOC_END_WITHOUT_DOC,
                    );
                    return;
                };
                doc.directives.doc_end = true;
                let (end_comment, end_offset) = resolve_end(
                    d.end.as_deref(),
                    d.offset + d.source.len(),
                    self.options.options.strict,
                    &mut self.sink,
                );
                self.decorate(&mut doc, true);
                if !end_comment.is_empty() {
                    doc.comment = Some(match doc.comment.take() {
                        Some(dc) => format!("{dc}\n{end_comment}"),
                        None => end_comment,
                    });
                }
                doc.range.end = text_size(end_offset);
                self.doc = Some(doc);
            }
            other => {
                self.sink.error(
                    Pos::node(other),
                    ErrorCode::UnexpectedToken,
                    errors::unsupported_stream_token(super::node_type(other)),
                );
            }
        }
    }

    fn end(&mut self, force_doc: bool, end_offset: usize) {
        if let Some(mut doc) = self.doc.take() {
            self.decorate(&mut doc, true);
            self.out.push(doc);
        } else if force_doc {
            let directives = self.directives.at_document();
            if self.at_directives {
                self.sink.error(
                    Pos::At(end_offset),
                    ErrorCode::MissingChar,
                    errors::MISSING_DOC_START_AT_END,
                );
            }
            let mut doc = YamlDocument {
                contents: None,
                errors: Vec::new(),
                warnings: Vec::new(),
                directives,
                range: NodeRange::new(0, end_offset, end_offset),
                comment: None,
                comment_before: None,
                header_comments: Vec::new(),
                ast: crate::ast::Ast::default(),
            };
            self.decorate(&mut doc, false);
            self.out.push(doc);
        }
    }
}
