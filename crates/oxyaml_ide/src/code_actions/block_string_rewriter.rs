//! yls `utils/block-string-rewriter.ts`.

use oxyaml_syntax::cst::{Scalar, Ty};

pub(super) struct BlockStringRewriter<'a> {
    pub(super) indentation: &'a str,
    pub(super) max_line_length: usize,
}

impl BlockStringRewriter<'_> {
    /// `writeFoldedBlockScalar` in yls `utils/block-string-rewriter.ts`.
    pub(super) fn write_folded_block_scalar(
        &self,
        node: &Scalar<'_>,
        content: &str,
    ) -> Option<String> {
        if !matches!(node.ty, Ty::DoubleQuotedScalar | Ty::SingleQuotedScalar) {
            return None;
        }
        let indent = self.indent_text(node.indent);
        let mut lines = Vec::new();
        for line in content.split('\n') {
            let mut remainder = line;
            while remainder.encode_utf16().count() > self.max_line_length {
                let mut units = 0;
                let location = remainder.char_indices().find_map(|(offset, ch)| {
                    if units >= self.max_line_length && ch == ' ' {
                        return Some(offset);
                    }
                    units += ch.len_utf16();
                    None
                });
                let Some(location) = location else { break };
                let head_end = location
                    + remainder[location..]
                        .bytes()
                        .take_while(|b| *b == b' ')
                        .count();
                if head_end == remainder.len() {
                    break;
                }
                lines.push(&remainder[..head_end - 1]);
                remainder = &remainder[head_end..];
            }
            lines.push(remainder);
            lines.push("\n");
        }
        lines.pop();

        let mut cleaned: Vec<&str> = Vec::with_capacity(lines.len());
        for line in lines {
            if !cleaned.is_empty()
                && !line.is_empty()
                && line.bytes().all(|b| matches!(b, b' ' | b'\t'))
            {
                if cleaned.last().is_some_and(|prev| empty_line(prev)) {
                    cleaned.pop();
                } else {
                    return None;
                }
            }
            cleaned.push(line);
        }

        let mut header = String::from(">");
        if !cleaned.last().is_some_and(|line| empty_line(line)) {
            header.push('-');
        } else if cleaned
            .iter()
            .rev()
            .nth(1)
            .is_some_and(|line| empty_line(line))
            && cleaned
                .iter()
                .rev()
                .nth(2)
                .is_none_or(|line| !empty_line(line))
        {
            cleaned.truncate(cleaned.len() - 2);
        } else {
            header.push('+');
        }
        Some(write_block_scalar(
            header, content, &indent, cleaned, empty_line,
        ))
    }

    /// `writeLiteralBlockScalar` in yls `utils/block-string-rewriter.ts`.
    pub(super) fn write_literal_block_scalar(
        &self,
        node: &Scalar<'_>,
        content: &str,
    ) -> Option<String> {
        if !matches!(node.ty, Ty::DoubleQuotedScalar | Ty::SingleQuotedScalar)
            || !content.contains('\n')
        {
            return None;
        }
        let indent = self.indent_text(node.indent);
        let mut lines: Vec<_> = content.split('\n').collect();
        let mut header = String::from("|");
        if !lines.last().is_some_and(|line| empty_line(line)) {
            header.push('-');
        } else if lines
            .iter()
            .rev()
            .nth(1)
            .is_none_or(|line| !empty_line(line))
        {
            lines.pop();
        } else {
            header.push('+');
        }
        Some(write_block_scalar(
            header,
            content,
            &indent,
            lines,
            str::is_empty,
        ))
    }

    fn indent_text(&self, current: usize) -> String {
        if self.indentation.is_empty() {
            return String::new();
        }
        let width = self.indentation.encode_utf16().count();
        self.indentation.repeat(current.div_ceil(width) + 1)
    }
}

fn empty_line(line: &str) -> bool {
    line.is_empty() || line == "\n"
}

/// The synthetic block-scalar branch of `stringifyToken` in eemeli/yaml `src/parse/cst-stringify.ts`.
fn write_block_scalar(
    mut header: String,
    content: &str,
    indent: &str,
    lines: Vec<&str>,
    bare_line: fn(&str) -> bool,
) -> String {
    if content.starts_with(' ') {
        header.push_str(&indent.encode_utf16().count().to_string());
    }
    for line in lines {
        header.push('\n');
        if !bare_line(line) {
            header.push_str(indent);
            header.push_str(line);
        }
    }
    header
}
