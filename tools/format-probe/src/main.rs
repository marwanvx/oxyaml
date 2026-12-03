#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::env;
use std::error::Error;
use std::fs;
use std::io::{self, Read};
use std::panic;
use std::path::Path;
use std::time::Instant;

use oxyaml_syntax::{ParseOptions, parse_with};
use pretty_yaml::config::{DashSpacing, FormatOptions, ProseWrap, Quotes};
use pretty_yaml::format_text;
use yaml_parser::{SyntaxError, SyntaxKind, SyntaxToken};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let mut paths = String::new();
    io::stdin().read_to_string(&mut paths)?;
    if let [mode, corpus] = args.as_slice()
        && mode == "--syntax-errors"
    {
        return syntax_errors(Path::new(corpus), &paths);
    }

    let [corpus, output, indent_width, print_width, single_quote, bracket_spacing, prose_wrap, trailing_comma]: [String; 8] =
        args.try_into().map_err(|_| {
            "expected corpus, output, indent width, print width, single quote, bracket spacing, prose wrap, trailing comma"
        })?;
    let mut options = FormatOptions::default();
    options.layout.indent_width = indent_width.parse()?;
    options.layout.print_width = print_width.parse()?;
    options.language.quotes = if single_quote.parse()? {
        Quotes::PreferSingle
    } else {
        Quotes::PreferDouble
    };
    // Prettier's bracketSpacing controls flow maps. Its flow sequences never pad brackets.
    options.language.brace_spacing = bracket_spacing.parse()?;
    // tabWidth controls nesting. The gap after a block sequence dash is always one space.
    options.language.indent_block_sequence_in_map = true;
    options.language.dash_spacing = DashSpacing::OneSpace;
    options.language.prefer_single_line = true;
    options.language.trim_trailing_whitespaces = false;
    options.language.prose_wrap = match prose_wrap.as_str() {
        "always" => ProseWrap::Always,
        "preserve" => ProseWrap::Preserve,
        _ => return Err("expected always or preserve".into()),
    };
    options.language.trailing_comma = match trailing_comma.as_str() {
        "all" => true,
        "none" => false,
        _ => return Err("expected all or none".into()),
    };
    options.language.ignore_comment_directive = "prettier-ignore".into();

    for path in paths.split_terminator('\0') {
        let text = fs::read_to_string(Path::new(&corpus).join(path))?;
        let start = Instant::now();
        let formatted = panic::catch_unwind(|| format(&text, &options));
        let nanos = start.elapsed().as_nanos();
        let status = match formatted {
            Ok(Ok(formatted)) if formatted == text => "unchanged",
            Ok(Ok(formatted)) => {
                let destination = Path::new(&output).join(path);
                if let Some(parent) = destination.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(destination, formatted)?;
                "changed"
            }
            Ok(Err(_)) => "syntax-error",
            Err(_) => "panic",
        };
        println!("{status}\t{nanos}");
    }
    Ok(())
}

fn syntax_errors(corpus: &Path, paths: &str) -> Result<(), Box<dyn Error>> {
    let options = ParseOptions::default();
    for path in paths.split_terminator('\0') {
        let source = fs::read_to_string(corpus.join(path))?;
        let parsed = parse_with(&source, &options, Some(&source));
        let codes: BTreeSet<_> = parsed
            .documents
            .iter()
            .flat_map(|doc| &doc.errors)
            .map(|error| error.code.as_str())
            .collect();
        println!("{}", codes.into_iter().collect::<Vec<_>>().join(","));
    }
    Ok(())
}

fn format(text: &str, options: &FormatOptions) -> Result<String, SyntaxError> {
    if text.trim_matches([' ', '\t', '\r', '\n']).is_empty() {
        return Ok(String::new());
    }
    if text.contains("prettier-ignore") {
        return format_text(text, options);
    }

    let formatted = format_scalars(text, options)?;
    Ok(indent_value_comments(
        text,
        formatted,
        options.layout.indent_width,
    ))
}

fn format_scalars(text: &str, options: &FormatOptions) -> Result<String, SyntaxError> {
    // Rewrite scalar tokens only. Comments and other scalars can contain the same characters.
    let may_need_rewrite = text.contains(r#"\""#)
        || text
            .as_bytes()
            .windows(3)
            .any(|bytes| matches!(bytes, [b'|' | b'>', b'+' | b'-', b'1'..=b'9']));
    if !may_need_rewrite {
        return format_text(text, options);
    }
    let syntax = yaml_parser::parse(text)?;
    let edits: Vec<_> = syntax
        .descendants_with_tokens()
        .filter_map(|element| match element.kind() {
            SyntaxKind::DOUBLE_QUOTED_SCALAR => {
                let token = element.into_token()?;
                let inner = token.text().strip_prefix('"')?.strip_suffix('"')?;
                // Prettier switches to single quotes when every escape is a double quote.
                if !inner.contains(r#"\""#) || inner.split(r#"\""#).any(|part| part.contains('\\'))
                {
                    return None;
                }
                let inner = inner.replace(r#"\""#, "\"").replace('\'', "''");
                Some((token.text_range(), format!("'{inner}'")))
            }
            SyntaxKind::CHOMPING_INDICATOR => {
                let chomp = element.into_node()?;
                let indent = chomp.next_sibling_or_token()?;
                if indent.kind() != SyntaxKind::INDENT_INDICATOR {
                    return None;
                }
                Some((
                    chomp.text_range().cover(indent.text_range()),
                    format!("{indent}{chomp}"),
                ))
            }
            _ => None,
        })
        .collect();
    if edits.is_empty() {
        return format_text(text, options);
    }
    let mut text = text.to_owned();
    for (range, replacement) in edits.into_iter().rev() {
        text.replace_range(
            usize::from(range.start())..usize::from(range.end()),
            &replacement,
        );
    }
    format_text(&text, options)
}

struct Comment<'a> {
    text: &'a str,
    start: usize,
    column: usize,
    value_column: Option<usize>,
}

fn indent_value_comments(source: &str, mut formatted: String, indent: usize) -> String {
    if !source.contains('#') {
        return formatted;
    }
    let Ok(before) = comments(source) else {
        return formatted;
    };
    if !before
        .iter()
        .any(|comment| comment.value_column.is_some_and(|key| comment.column > key))
    {
        return formatted;
    }
    let Ok(after) = comments(&formatted) else {
        return formatted;
    };
    if before.len() != after.len() || before.iter().zip(&after).any(|(a, b)| a.text != b.text) {
        return formatted;
    }
    let edits: Vec<_> = before
        .iter()
        .zip(after)
        .filter_map(|(before, after)| {
            let source_key = before.value_column?;
            let formatted_key = after.value_column?;
            // Prettier treats these comments as part of the empty value.
            if before.column <= source_key || after.column == formatted_key + indent {
                return None;
            }
            Some((
                after.start - after.column..after.start,
                formatted_key + indent,
            ))
        })
        .collect();
    for (range, indent) in edits.into_iter().rev() {
        formatted.replace_range(range, &" ".repeat(indent));
    }
    formatted
}

fn comments(text: &str) -> Result<Vec<Comment<'_>>, SyntaxError> {
    use SyntaxKind::*;

    let tree = yaml_parser::parse(text)?;
    let line_prefix = |start: usize| text[..start].rsplit(['\r', '\n']).next().unwrap_or("");
    let mut comments = Vec::new();
    let mut previous: Option<SyntaxToken> = None;
    let mut before_previous = None;
    for token in tree
        .descendants_with_tokens()
        .filter_map(|element| element.into_token())
    {
        match token.kind() {
            COMMENT => {
                let start = usize::from(token.text_range().start());
                let prefix = line_prefix(start);
                let value_column = previous
                    .as_ref()
                    .filter(|_| prefix.trim_matches([' ', '\t']).is_empty())
                    .and_then(|token| match (token.kind(), before_previous) {
                        (COLON, _) => token.parent().filter(|node| node.kind() == BLOCK_MAP_ENTRY),
                        (R_BRACE, Some(L_BRACE)) | (R_BRACKET, Some(L_BRACKET)) => {
                            let value = token.parent()?.parent()?.parent()?;
                            if value.kind() != BLOCK_MAP_VALUE {
                                return None;
                            }
                            value.parent()
                        }
                        _ => None,
                    })
                    .map(|entry| line_prefix(usize::from(entry.text_range().start())).len());
                let end = usize::from(token.text_range().end());
                comments.push(Comment {
                    text: text[start..end].trim_end(),
                    start,
                    column: prefix.len(),
                    value_column,
                });
            }
            WHITESPACE => {}
            _ => {
                before_previous = previous.as_ref().map(SyntaxToken::kind);
                previous = Some(token);
            }
        }
    }
    Ok(comments)
}
