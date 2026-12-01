//! Port of `compose/resolve-end.js`.

use super::{Pos, Sink};
use crate::cst::{Tok, Ty};
use crate::errors::{self, ErrorCode};

/// `resolveEnd(end, offset, reqSpace, onError)`: the comment of a node's end tokens and where they end.
pub(crate) fn resolve_end(
    end: Option<&[Tok<'_>]>,
    mut offset: usize,
    req_space: bool,
    sink: &mut Sink<'_>,
) -> (String, usize) {
    let mut comment = String::new();
    if let Some(end) = end {
        let mut has_space = false;
        let mut sep = String::new();
        for token in end {
            match token.ty {
                Ty::Space => has_space = true,
                Ty::Comment => {
                    if req_space && !has_space {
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
                        comment.push_str(&sep);
                        comment.push_str(cb);
                    }
                    sep.clear();
                }
                Ty::Newline => {
                    if !comment.is_empty() {
                        sep.push_str(token.source);
                    }
                    has_space = true;
                }
                ty => {
                    sink.error(
                        Pos::tok(token),
                        ErrorCode::UnexpectedToken,
                        errors::unexpected_at_node_end(ty.as_str()),
                    );
                }
            }
            offset = sink.advance(offset, token.source);
        }
    }
    (comment, offset)
}
