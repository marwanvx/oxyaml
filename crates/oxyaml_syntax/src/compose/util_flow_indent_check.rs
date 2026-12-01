//! Port of `compose/util-flow-indent-check.js`.

use super::util_contains_newline::contains_newline;
use super::{Pos, Res, Sink, Thrown};
use crate::cst::Node;
use crate::errors::{self, ErrorCode};

/// `flowIndentCheck(indent, fc, onError)`. Throws like upstream when a flow collection has no end token.
pub(crate) fn flow_indent_check(
    indent: usize,
    fc: Option<&Node<'_>>,
    sink: &mut Sink<'_>,
) -> Res<()> {
    if let Some(fc @ Node::Flow(f)) = fc {
        let Some(end) = f.end.first() else {
            return Err(Thrown(errors::undefined_property("indent")));
        };
        if end.indent == indent
            && (end.source == "]" || end.source == "}")
            && contains_newline(Some(fc))
        {
            sink.report(
                Pos::tok(end),
                ErrorCode::BadIndent,
                errors::FLOW_END_INDENT,
                true,
            );
        }
    }
    Ok(())
}
