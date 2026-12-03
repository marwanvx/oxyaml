use std::rc::Rc;

use super::builders::Align;
use super::printer::PrintOptions;
use super::{MAX_STRING_LENGTH, PrintError};

#[derive(Clone, Copy)]
enum IndentCommand<'a> {
    Indent,
    Dedent,
    Width(f64),
    String(&'a str),
}

/// `Indent` and the default `ROOT_INDENT` from Prettier's `document/printer/indent.js`.
#[derive(Clone, Default)]
pub(super) struct Indent<'a> {
    pub(super) value: String,
    pub(super) length: f64,
    queue: Vec<IndentCommand<'a>>,
    pub(super) root: Option<Rc<Self>>,
}

/// Convert a measured string length to Prettier's JS numeric column.
#[allow(clippy::cast_precision_loss)]
pub(super) fn column_count(length: usize) -> f64 {
    length as f64
}

/// String.repeat in Prettier's `document/printer/indent.js`.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn add_repeated(value: &mut String, character: char, count: f64) -> Result<(), PrintError> {
    if count.trunc() < 0.0 || count.is_infinite() {
        return Err(PrintError::OutputTooLarge);
    }
    let count = count as usize;
    if count > MAX_STRING_LENGTH {
        return Err(PrintError::OutputTooLarge);
    }
    value
        .try_reserve(count)
        .map_err(|_| PrintError::OutputTooLarge)?;
    value.extend(std::iter::repeat_n(character, count));
    Ok(())
}

/// `generateIndent` from Prettier's `document/printer/indent.js`.
fn generate_indent<'a>(
    indent: &Indent<'a>,
    command: IndentCommand<'a>,
    options: PrintOptions,
) -> Result<Rc<Indent<'a>>, PrintError> {
    let mut queue = indent.queue.clone();
    if matches!(command, IndentCommand::Dedent) {
        queue.pop();
    } else {
        queue.push(command);
    }

    let mut value = String::new();
    let mut length = 0.0;
    let mut last_tabs = 0.0;
    let mut last_spaces = 0.0;
    for command in &queue {
        match command {
            IndentCommand::Indent => {
                flush(
                    &mut value,
                    &mut length,
                    &mut last_tabs,
                    &mut last_spaces,
                    options,
                )?;
                if options.use_tabs {
                    add_tabs(&mut value, &mut length, 1.0, options.tab_width)?;
                } else {
                    add_spaces(&mut value, &mut length, options.tab_width)?;
                }
            }
            IndentCommand::String(text) => {
                flush(
                    &mut value,
                    &mut length,
                    &mut last_tabs,
                    &mut last_spaces,
                    options,
                )?;
                value
                    .try_reserve(text.len())
                    .map_err(|_| PrintError::OutputTooLarge)?;
                value.push_str(text);
                length += column_count(text.encode_utf16().count());
            }
            IndentCommand::Width(width) => {
                last_tabs += 1.0;
                last_spaces += width;
            }
            IndentCommand::Dedent => {}
        }
    }

    flush_spaces(&mut value, &mut length, last_spaces)?;
    Ok(Rc::new(Indent {
        value,
        length,
        queue,
        root: indent.root.clone(),
    }))
}

/// `addTabs` from Prettier's `document/printer/indent.js`.
fn add_tabs(
    value: &mut String,
    length: &mut f64,
    count: f64,
    tab_width: f64,
) -> Result<(), PrintError> {
    add_repeated(value, '\t', count)?;
    *length += tab_width * count;
    Ok(())
}

/// `addSpaces` from Prettier's `document/printer/indent.js`.
fn add_spaces(value: &mut String, length: &mut f64, count: f64) -> Result<(), PrintError> {
    add_repeated(value, ' ', count)?;
    *length += count;
    Ok(())
}

/// `flush` from Prettier's `document/printer/indent.js`.
fn flush(
    value: &mut String,
    length: &mut f64,
    last_tabs: &mut f64,
    last_spaces: &mut f64,
    options: PrintOptions,
) -> Result<(), PrintError> {
    if options.use_tabs {
        if *last_tabs > 0.0 {
            add_tabs(value, length, *last_tabs, options.tab_width)?;
        }
    } else {
        flush_spaces(value, length, *last_spaces)?;
    }
    *last_tabs = 0.0;
    *last_spaces = 0.0;
    Ok(())
}

/// `flushSpaces` from Prettier's `document/printer/indent.js`.
fn flush_spaces(value: &mut String, length: &mut f64, last_spaces: f64) -> Result<(), PrintError> {
    if last_spaces > 0.0 {
        add_spaces(value, length, last_spaces)?;
    }
    Ok(())
}

/// `makeAlign` from Prettier's `document/printer/indent.js`.
pub(super) fn make_align<'a>(
    indent: &Rc<Indent<'a>>,
    alignment: &'a Align,
    options: PrintOptions,
) -> Result<Rc<Indent<'a>>, PrintError> {
    let command = match alignment {
        Align::Width(width) if *width == 0.0 || width.is_nan() => return Ok(Rc::clone(indent)),
        Align::Text(text) if text.is_empty() => return Ok(Rc::clone(indent)),
        Align::Root => {
            return Ok(Rc::new(Indent {
                root: Some(Rc::clone(indent)),
                ..(**indent).clone()
            }));
        }
        Align::Width(width) if *width == f64::NEG_INFINITY => {
            return Ok(indent.root.clone().unwrap_or_default());
        }
        Align::Width(width) if *width < 0.0 => IndentCommand::Dedent,
        Align::Width(width) => IndentCommand::Width(*width),
        Align::Text(text) => IndentCommand::String(text),
    };
    generate_indent(indent, command, options)
}

/// `makeIndent` from Prettier's `document/printer/indent.js`.
pub(super) fn make_indent<'a>(
    indent: &Indent<'a>,
    options: PrintOptions,
) -> Result<Rc<Indent<'a>>, PrintError> {
    generate_indent(indent, IndentCommand::Indent, options)
}
