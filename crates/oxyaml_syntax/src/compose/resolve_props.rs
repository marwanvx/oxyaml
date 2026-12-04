//! Port of `compose/resolve-props.js`.

use super::{Pos, Sink, node_offset, node_type};
use crate::cst::{self, Tok, Ty};
use crate::errors::{self, ErrorCode};

/// What resolveProps reads of its `next` option: a CST node or token.
#[derive(Clone, Copy)]
pub(crate) struct Next {
    pub ty: &'static str,
    pub offset: usize,
    /// `next.type === 'scalar' && next.source === ''`
    pub empty_plain: bool,
}

impl Next {
    pub(crate) fn of_node(n: &cst::Node<'_>) -> Next {
        Next {
            ty: node_type(n),
            offset: node_offset(n),
            empty_plain: matches!(n, cst::Node::Scalar(s) if s.ty == Ty::Scalar && s.source.is_empty()),
        }
    }
    pub(crate) fn of_tok(t: &Tok<'_>) -> Next {
        Next {
            ty: t.ty.as_str(),
            offset: t.offset,
            empty_plain: t.ty == Ty::Scalar && t.source.is_empty(),
        }
    }
}

pub(crate) struct PropsOpts {
    pub flow: Option<&'static str>,
    pub indicator: Ty,
    pub next: Option<Next>,
    pub offset: usize,
    pub parent_indent: usize,
    pub start_on_newline: bool,
}

/// The result of `resolveProps`.
pub(crate) struct Props<'a> {
    pub comma: Option<&'a Tok<'a>>,
    pub found: Option<&'a Tok<'a>>,
    pub space_before: bool,
    pub comment: String,
    pub has_newline: bool,
    pub anchor: Option<&'a Tok<'a>>,
    /// The first anchor token (`anchor` is the last one).
    pub first_anchor: Option<&'a Tok<'a>>,
    pub tag: Option<&'a Tok<'a>>,
    pub newline_after_prop: Option<&'a Tok<'a>>,
    pub end: usize,
    pub start: usize,
}

pub(crate) fn resolve_props<'a>(
    tokens: &'a [Tok<'a>],
    o: &PropsOpts,
    sink: &mut Sink<'_>,
) -> Props<'a> {
    let found = tokens.first().filter(|t| t.ty == o.indicator);
    let spaces = &tokens[usize::from(found.is_some())..];
    if spaces
        .iter()
        .all(|t| t.ty == Ty::Space && (o.flow.is_some() || !t.source.contains('\t')))
    {
        let end = tokens
            .last()
            .map_or(o.offset, |t| t.offset + t.source.len());
        return Props {
            comma: None,
            found,
            space_before: false,
            comment: String::new(),
            has_newline: false,
            anchor: None,
            first_anchor: None,
            tag: None,
            newline_after_prop: None,
            end,
            start: end,
        };
    }
    resolve_props_full(tokens, o, sink)
}

fn resolve_props_full<'a>(tokens: &'a [Tok<'a>], o: &PropsOpts, sink: &mut Sink<'_>) -> Props<'a> {
    let mut space_before = false;
    let mut at_newline = o.start_on_newline;
    let mut has_space = o.start_on_newline;
    let mut comment = String::new();
    let mut comment_sep = String::new();
    let mut has_newline = false;
    let mut req_space = false;
    let mut tab: Option<&Tok<'_>> = None;
    let mut anchor = None;
    let mut first_anchor = None;
    let mut tag = None;
    let mut newline_after_prop = None;
    let mut comma = None;
    let mut found = None;
    let mut start: Option<usize> = None;
    let flow = o.flow;
    for token in tokens {
        if req_space {
            if token.ty != Ty::Space && token.ty != Ty::Newline && token.ty != Ty::Comma {
                sink.error(
                    Pos::At(token.offset),
                    ErrorCode::MissingChar,
                    errors::PROPS_NEED_SPACE,
                );
            }
            req_space = false;
        }
        if let Some(t) = tab.take() {
            if at_newline && token.ty != Ty::Comment && token.ty != Ty::Newline {
                sink.error(Pos::tok(t), ErrorCode::TabAsIndent, errors::TAB_AS_INDENT);
            }
        }
        match token.ty {
            Ty::Space => {
                // At the doc level, tabs at line start may be parsed as leading white space rather than
                // indentation. In a flow collection, only the parser handles indent.
                if flow.is_none()
                    && (o.indicator != Ty::DocStart
                        || o.next.is_none_or(|n| n.ty != "flow-collection"))
                    && token.source.contains('\t')
                {
                    tab = Some(token);
                }
                has_space = true;
            }
            Ty::Comment => {
                if !has_space {
                    sink.error(
                        Pos::tok(token),
                        ErrorCode::MissingChar,
                        errors::COMMENT_NEEDS_SPACE,
                    );
                }
                let cb = if token.source.len() > 1 {
                    &token.source[1..]
                } else {
                    " "
                };
                if comment.is_empty() {
                    comment.push_str(cb);
                } else {
                    comment.push_str(&comment_sep);
                    comment.push_str(cb);
                }
                comment_sep.clear();
                at_newline = false;
            }
            Ty::Newline => {
                if at_newline {
                    if !comment.is_empty() {
                        comment.push_str(token.source);
                    } else if found.is_none() || o.indicator != Ty::SeqItemInd {
                        space_before = true;
                    }
                } else {
                    comment_sep.push_str(token.source);
                }
                at_newline = true;
                has_newline = true;
                if anchor.is_some() || tag.is_some() {
                    newline_after_prop = Some(token);
                }
                has_space = true;
            }
            Ty::Anchor => {
                if anchor.is_some() {
                    sink.error(
                        Pos::tok(token),
                        ErrorCode::MultipleAnchors,
                        errors::MULTIPLE_ANCHORS,
                    );
                }
                if token.source.ends_with(':') {
                    sink.report(
                        Pos::At(token.offset + token.source.len() - 1),
                        ErrorCode::BadAlias,
                        errors::ANCHOR_ENDING_IN_COLON,
                        true,
                    );
                }
                anchor = Some(token);
                first_anchor.get_or_insert(token);
                start.get_or_insert(token.offset);
                at_newline = false;
                has_space = false;
                req_space = true;
            }
            Ty::Tag => {
                if tag.is_some() {
                    sink.error(
                        Pos::tok(token),
                        ErrorCode::MultipleTags,
                        errors::MULTIPLE_TAGS,
                    );
                }
                tag = Some(token);
                start.get_or_insert(token.offset);
                at_newline = false;
                has_space = false;
                req_space = true;
            }
            ty if ty == o.indicator => {
                // Could here handle preceding comments differently
                if anchor.is_some() || tag.is_some() {
                    sink.error(
                        Pos::tok(token),
                        ErrorCode::BadPropOrder,
                        errors::props_after_indicator(token.source),
                    );
                }
                if found.is_some() {
                    sink.error(
                        Pos::tok(token),
                        ErrorCode::UnexpectedToken,
                        errors::unexpected_in(token.source, flow),
                    );
                }
                found = Some(token);
                at_newline = o.indicator == Ty::SeqItemInd || o.indicator == Ty::ExplicitKeyInd;
                has_space = false;
            }
            Ty::Comma if flow.is_some() => {
                if comma.is_some() {
                    sink.error(
                        Pos::tok(token),
                        ErrorCode::UnexpectedToken,
                        errors::unexpected_comma_in(flow.unwrap_or_default()),
                    );
                }
                comma = Some(token);
                at_newline = false;
                has_space = false;
            }
            ty => {
                sink.error(
                    Pos::tok(token),
                    ErrorCode::UnexpectedToken,
                    errors::unexpected_token_kind(ty.as_str()),
                );
                at_newline = false;
                has_space = false;
            }
        }
    }
    let end = tokens
        .last()
        .map_or(o.offset, |l| l.offset + l.source.len());
    if req_space {
        if let Some(next) = o.next {
            if next.ty != "space"
                && next.ty != "newline"
                && next.ty != "comma"
                && !(next.ty == "scalar" && next.empty_plain)
            {
                sink.error(
                    Pos::At(next.offset),
                    ErrorCode::MissingChar,
                    errors::PROPS_NEED_SPACE,
                );
            }
        }
    }
    if let Some(t) = tab {
        if (at_newline && t.indent <= o.parent_indent)
            || o.next
                .is_some_and(|n| n.ty == "block-map" || n.ty == "block-seq")
        {
            sink.error(Pos::tok(t), ErrorCode::TabAsIndent, errors::TAB_AS_INDENT);
        }
    }
    Props {
        comma,
        found,
        space_before,
        comment,
        has_newline,
        anchor,
        first_anchor,
        tag,
        newline_after_prop,
        end,
        start: start.unwrap_or(end),
    }
}
