use std::borrow::Cow;

use oxyaml_syntax::js_trim;

use super::ast::{self, Ast, YamlSyntaxError};
use super::doc::{self, Doc, EndOfLine, PrintError, PrintOptions};
use super::options::FormatOptions;
use super::path::AstPath;
use super::printer::PrintContext;

/// Errors returned when formatting rejects input or hits a printer limit.
#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    #[error(transparent)]
    Syntax(#[from] YamlSyntaxError),
    #[error(transparent)]
    Print(#[from] PrintError),
    #[error("anchor has no value")]
    MissingAnchorValue,
    #[error("unexpected AST offset")]
    InvalidOffset,
}

/// Format YAML source text using Prettier 3.10.1's YAML printer.
///
/// Mirrors Prettier's `main/core.js` (`normalizeInputAndOptions`, `coreFormat`) and
/// `main/ast-to-doc.js` (`printAstToDoc`) with `endOfLine: "lf"` and `useTabs: false` as
/// configured by yls's `services/yamlFormatter.ts`.
///
/// # Errors
/// Returns `FormatError` when parsing fails (as Prettier rejects invalid YAML) or the document
/// printer rejects the output.
#[allow(clippy::cast_precision_loss)]
pub fn format(original_text: &str, options: &FormatOptions) -> Result<String, FormatError> {
    let has_bom = original_text.starts_with('\u{FEFF}');
    let stripped = original_text
        .strip_prefix('\u{FEFF}')
        .unwrap_or(original_text);
    let text = normalize_end_of_line(stripped);

    if js_trim(&text).is_empty() {
        return Ok(if has_bom {
            "\u{FEFF}".to_owned()
        } else {
            String::new()
        });
    }

    let ast = ast::parse(&text)?;
    let doc = print_ast_to_doc(&ast, &text, *options)?;
    let mut formatted = doc::print_doc_to_string(
        &doc,
        PrintOptions {
            print_width: options.print_width as f64,
            tab_width: options.tab_width as f64,
            use_tabs: false,
            end_of_line: EndOfLine::Lf,
        },
    )?;

    if has_bom {
        formatted.insert(0, '\u{FEFF}');
    }
    Ok(formatted)
}

/// `normalizeEndOfLine` from Prettier's `common/end-of-line.js`.
fn normalize_end_of_line(text: &str) -> Cow<'_, str> {
    if !text.contains('\r') {
        return Cow::Borrowed(text);
    }
    let mut normalized = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('\r') {
        normalized.push_str(&rest[..pos]);
        normalized.push('\n');
        let after = &rest[pos + 1..];
        rest = after.strip_prefix('\n').unwrap_or(after);
    }
    normalized.push_str(rest);
    Cow::Owned(normalized)
}

/// `printAstToDoc` from Prettier's `main/ast-to-doc.js` for YAML (comments printed by the printer).
fn print_ast_to_doc(
    ast: &Ast,
    original_text: &str,
    options: FormatOptions,
) -> Result<Doc, FormatError> {
    let mut path = AstPath::new(ast);
    let mut ctx = PrintContext::new(ast, original_text, options);
    ctx.print_current(&mut path)
}
