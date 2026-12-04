//! Port of `compose/resolve-block-scalar.js`.

use super::resolve_flow_scalar::{Resolved, ScalarText};
use super::{Ctx, Pos, Res, Sink, Thrown, node_source_len, node_type};
use crate::cst::{BlockScalar, Prop, Ty};
use crate::errors::{self, ErrorCode};
use crate::js::JsString;
use crate::nodes::ScalarStyle;

struct Header {
    mode: char,
    indent: usize,
    chomp: char,
    comment: String,
    length: usize,
}

pub(crate) fn resolve_block_scalar(
    ctx: &Ctx,
    scalar: &BlockScalar<'_>,
    sink: &mut Sink<'_>,
) -> Res<Resolved<'static>> {
    let start = scalar.offset;
    let Some(header) = parse_block_scalar_header(scalar, ctx.options.strict, sink)? else {
        return Ok(Resolved {
            value: ScalarText::Borrowed(""),
            style: None,
            comment: String::new(),
            range: [start, start, start],
        });
    };
    let style = if header.mode == '>' {
        ScalarStyle::BlockFolded
    } else {
        ScalarStyle::BlockLiteral
    };
    let lines = if scalar.source.is_empty() {
        Vec::new()
    } else {
        split_lines(scalar.source)
    };
    // determine the end of content & start of chomping
    let mut chomp_start = lines.len();
    for i in (0..lines.len()).rev() {
        let content = lines[i].1;
        if content.is_empty() || content == "\r" {
            chomp_start = i;
        } else {
            break;
        }
    }
    // shortcut for empty contents
    if chomp_start == 0 {
        let value = if header.chomp == '+' && !lines.is_empty() {
            "\n".repeat(1.max(lines.len() - 1))
        } else {
            String::new()
        };
        let mut end = start + header.length;
        if !scalar.source.is_empty() {
            end += scalar.source.len();
        }
        return Ok(Resolved {
            value: ScalarText::Decoded(JsString::Valid(value)),
            style: Some(style),
            comment: header.comment,
            range: [start, end, end],
        });
    }
    // find the indentation level to trim from start
    let mut trim_indent = scalar.indent + header.indent;
    let mut offset = scalar.offset + header.length;
    let mut content_start = 0;
    for (i, (indent, content)) in lines.iter().enumerate().take(chomp_start) {
        if content.is_empty() || *content == "\r" {
            if header.indent == 0 && indent.len() > trim_indent {
                trim_indent = indent.len();
            }
        } else {
            if indent.len() < trim_indent {
                sink.error(
                    Pos::At(offset + indent.len()),
                    ErrorCode::MissingChar,
                    errors::BLOCK_MORE_INDENTED_EMPTY,
                );
            }
            if header.indent == 0 {
                trim_indent = indent.len();
            }
            content_start = i;
            if trim_indent == 0 && !ctx.at_root {
                sink.error(
                    Pos::At(offset),
                    ErrorCode::BadIndent,
                    errors::BLOCK_IN_COLLECTION_INDENT,
                );
            }
            break;
        }
        offset += indent.len() + content.len() + 1;
    }
    // include trailing more-indented empty lines in content
    let mut i = lines.len();
    while i > 0 {
        i -= 1;
        if i < chomp_start {
            break;
        }
        if lines[i].0.len() > trim_indent {
            chomp_start = i + 1;
        }
    }
    let after_trim = |indent: &str| indent.get(trim_indent..).unwrap_or("").to_owned();
    let mut value = String::new();
    let mut sep = "";
    let mut prev_more_indented = false;
    // leading whitespace is kept intact
    for line in lines.iter().take(content_start) {
        value.push_str(&after_trim(line.0));
        value.push('\n');
    }
    for line in lines.iter().take(chomp_start).skip(content_start) {
        let (mut indent, mut content) = *line;
        offset += indent.len() + content.len() + 1;
        let crlf = content.ends_with('\r');
        if crlf {
            content = &content[..content.len() - 1];
        }
        if !content.is_empty() && indent.len() < trim_indent {
            let message = errors::block_less_indented(header.indent != 0);
            sink.error(
                Pos::At(offset.saturating_sub(content.len() + if crlf { 2 } else { 1 })),
                ErrorCode::BadIndent,
                message,
            );
            indent = "";
        }
        if style == ScalarStyle::BlockLiteral {
            value.push_str(sep);
            value.push_str(&after_trim(indent));
            value.push_str(content);
            sep = "\n";
        } else if indent.len() > trim_indent || content.starts_with('\t') {
            // more-indented content within a folded block
            if sep == " " {
                sep = "\n";
            } else if !prev_more_indented && sep == "\n" {
                sep = "\n\n";
            }
            value.push_str(sep);
            value.push_str(&after_trim(indent));
            value.push_str(content);
            sep = "\n";
            prev_more_indented = true;
        } else if content.is_empty() {
            // empty line
            if sep == "\n" {
                value.push('\n');
            } else {
                sep = "\n";
            }
        } else {
            value.push_str(sep);
            value.push_str(content);
            sep = " ";
            prev_more_indented = false;
        }
    }
    match header.chomp {
        '-' => {}
        '+' => {
            for line in lines.iter().skip(chomp_start) {
                value.push('\n');
                value.push_str(&after_trim(line.0));
            }
            if !value.ends_with('\n') {
                value.push('\n');
            }
        }
        _ => value.push('\n'),
    }
    let end = start + header.length + scalar.source.len();
    Ok(Resolved {
        value: ScalarText::Decoded(JsString::Valid(value)),
        style: Some(style),
        comment: header.comment,
        range: [start, end, end],
    })
}

/// `parseBlockScalarHeader(scalar, strict, onError)`
fn parse_block_scalar_header(
    scalar: &BlockScalar<'_>,
    strict: bool,
    sink: &mut Sink<'_>,
) -> Res<Option<Header>> {
    let offset = scalar.offset;
    let props = &scalar.props;
    let Some(first) = props.first() else {
        return Err(Thrown(errors::undefined_property("type")));
    };
    let source = match first {
        Prop::Tok(t) if t.ty == Ty::BlockScalarHeader => t.source,
        Prop::Tok(t) => {
            sink.error(
                Pos::tok(t),
                ErrorCode::Impossible,
                errors::BLOCK_HEADER_NOT_FOUND,
            );
            return Ok(None);
        }
        Prop::Node(n) => {
            sink.error(
                Pos::node(n),
                ErrorCode::Impossible,
                errors::BLOCK_HEADER_NOT_FOUND,
            );
            return Ok(None);
        }
    };
    let mode = source.chars().next().unwrap_or('|');
    let mut indent = 0;
    let mut chomp = '\0';
    let mut error: Option<usize> = None;
    for (i, ch) in source.char_indices().skip(1) {
        if chomp == '\0' && (ch == '-' || ch == '+') {
            chomp = ch;
        } else {
            // Number(ch): only the digits 1-9 are truthy
            let n = ch
                .to_digit(10)
                .filter(|d| *d != 0)
                .and_then(|d| usize::try_from(d).ok());
            match n {
                Some(n) if indent == 0 => indent = n,
                _ if error.is_none() => error = Some(offset + i),
                _ => {}
            }
        }
    }
    if let Some(e) = error {
        sink.error(
            Pos::At(e),
            ErrorCode::UnexpectedToken,
            errors::block_header_extra(source),
        );
    }
    let mut has_space = false;
    let mut comment = String::new();
    let mut length = source.len();
    for p in props.iter().skip(1) {
        match p {
            Prop::Tok(t) => match t.ty {
                Ty::Space | Ty::Newline => {
                    if t.ty == Ty::Space {
                        has_space = true;
                    }
                    length += t.source.len();
                }
                Ty::Comment => {
                    if strict && !has_space {
                        sink.error(
                            Pos::tok(t),
                            ErrorCode::MissingChar,
                            errors::COMMENT_NEEDS_SPACE,
                        );
                    }
                    length += t.source.len();
                    t.source.get(1..).unwrap_or("").clone_into(&mut comment);
                }
                ty => {
                    sink.error(
                        Pos::tok(t),
                        ErrorCode::UnexpectedToken,
                        errors::block_header_token(ty.as_str()),
                    );
                    length += t.source.len();
                }
            },
            Prop::Node(n) => {
                if let crate::cst::Node::Error { message, .. } = &**n {
                    sink.error(
                        Pos::node(n),
                        ErrorCode::UnexpectedToken,
                        message.to_string(),
                    );
                } else {
                    sink.error(
                        Pos::node(n),
                        ErrorCode::UnexpectedToken,
                        errors::block_header_token(node_type(n)),
                    );
                }
                // node.source is a string for error tokens; the default case adds it only if it is a non-empty string
                length += node_source_len(n).unwrap_or(0);
            }
        }
    }
    Ok(Some(Header {
        mode,
        indent,
        chomp,
        comment,
        length,
    }))
}

/// `splitLines(source)`: lines as `[indent, content]`.
fn split_lines(source: &str) -> Vec<(&str, &str)> {
    // source.split(/\n( *)/): the text between newlines, each followed by the spaces after its newline
    let mut parts: Vec<&str> = Vec::new();
    let mut rest = source;
    loop {
        match rest.find('\n') {
            Some(nl) => {
                parts.push(&rest[..nl]);
                let after = &rest[nl + 1..];
                let spaces = after.bytes().take_while(|b| *b == b' ').count();
                parts.push(&after[..spaces]);
                rest = &after[spaces..];
            }
            None => {
                parts.push(rest);
                break;
            }
        }
    }
    let first = parts[0];
    let lead = first.bytes().take_while(|b| *b == b' ').count();
    let mut lines = vec![(&first[..lead], &first[lead..])];
    let mut i = 1;
    while i + 1 < parts.len() {
        lines.push((parts[i], parts[i + 1]));
        i += 2;
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::split_lines;

    #[test]
    fn split_lines_pairs_indent_and_content() {
        assert_eq!(
            split_lines("a\n  b\n\n c"),
            vec![("", "a"), ("  ", "b"), ("", ""), (" ", "c")]
        );
        assert_eq!(split_lines("  a\n"), vec![("  ", "a"), ("", "")]);
    }
}
