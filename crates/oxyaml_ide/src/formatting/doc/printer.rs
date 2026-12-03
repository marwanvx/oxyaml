use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use oxyaml_syntax::MAX_DEPTH;

use super::PrintError;
use super::builders::{Doc, GroupId, GroupOptions, HARDLINE_WITHOUT_BREAK_PARENT, Line, Node};
use super::indent::{Indent, column_count, make_align, make_indent};
use super::print_result::write;
use super::trim_indentation::trim_indentation;
use super::utilities::propagate_breaks;
use super::width::get_string_width;

/// The LF option from Prettier's `common/end-of-line.js`.
#[derive(Clone, Copy, Default)]
pub enum EndOfLine {
    #[default]
    Lf,
}

/// Printer options from Prettier's `document/printer/printer.js`.
#[derive(Clone, Copy)]
pub struct PrintOptions {
    pub print_width: f64,
    pub tab_width: f64,
    pub use_tabs: bool,
    pub end_of_line: EndOfLine,
}

/// `MODE_BREAK` and `MODE_FLAT` from Prettier's `document/printer/printer.js`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Break,
    Flat,
}

/// The fields `fits` reads from a command in Prettier's `document/printer/printer.js`.
#[derive(Clone, Copy)]
struct Layout<'doc> {
    mode: Mode,
    doc: &'doc Doc,
    fill_offset: usize,
}

impl<'doc> Layout<'doc> {
    fn new(mode: Mode, doc: &'doc Doc) -> Self {
        Self {
            mode,
            doc,
            fill_offset: 0,
        }
    }
}

/// `Command` from Prettier's `document/printer/printer.js`.
struct Command<'doc> {
    indent: Rc<Indent<'doc>>,
    layout: Layout<'doc>,
}

impl<'doc> Command<'doc> {
    fn with_layout(&self, layout: Layout<'doc>) -> Self {
        Self {
            indent: Rc::clone(&self.indent),
            layout,
        }
    }
}

type GroupModeMap = HashMap<GroupId, Mode>;

/// `fits` from Prettier's `document/printer/printer.js`.
fn fits<'doc>(
    mut commands: Vec<Layout<'doc>>,
    rest_commands: &[Command<'doc>],
    mut remaining_width: f64,
    mut has_line_suffix: bool,
    group_mode_map: &GroupModeMap,
    must_be_flat: bool,
    broken: &HashSet<*const Node>,
) -> Result<bool, PrintError> {
    if remaining_width == f64::INFINITY {
        return Ok(true);
    }

    let mut rest = rest_commands.iter().rev();
    let mut has_pending_space = false;
    let mut output = String::new();
    while remaining_width >= 0.0 {
        let Some(Layout {
            mode,
            doc,
            fill_offset,
        }) = commands.pop()
        else {
            let Some(command) = rest.next() else {
                return Ok(true);
            };
            commands.push(command.layout);
            continue;
        };
        let node = doc.node();
        match node {
            Node::String(text) => {
                if !text.is_empty() {
                    if has_pending_space {
                        write(&mut output, " ")?;
                        remaining_width -= 1.0;
                        has_pending_space = false;
                    }
                    write(&mut output, text)?;
                    remaining_width -= column_count(get_string_width(text));
                }
            }
            Node::Array(parts) | Node::Fill(parts) => {
                commands.extend(
                    parts
                        .iter()
                        .skip(fill_offset)
                        .rev()
                        .map(|doc| Layout::new(mode, doc)),
                );
            }
            Node::Indent(contents)
            | Node::Align(_, contents)
            | Node::IndentIfBreak { contents, .. }
            | Node::Label(_, contents) => commands.push(Layout::new(mode, contents)),
            Node::Trim => remaining_width += column_count(trim_indentation(&mut output)),
            Node::Group { contents, options } => {
                let should_break =
                    options.should_break || broken.contains(&std::ptr::from_ref(node));
                if must_be_flat && should_break {
                    return Ok(false);
                }
                let group_mode = if should_break { Mode::Break } else { mode };
                let contents = match &options.expanded_states {
                    Some(states) if group_mode == Mode::Break => {
                        states.last().ok_or(PrintError::EmptyExpandedStates)?
                    }
                    _ => contents,
                };
                commands.push(Layout::new(group_mode, contents));
            }
            Node::IfBreak {
                contents: [broken, flat],
                group_id,
            } => {
                let group_mode = group_id.map_or(mode, |id| {
                    group_mode_map.get(&id).copied().unwrap_or(Mode::Flat)
                });
                let contents = if group_mode == Mode::Break {
                    broken
                } else {
                    flat
                };
                if !matches!(contents.node(), Node::String(text) if text.is_empty()) {
                    commands.push(Layout::new(mode, contents));
                }
            }
            Node::Line(line) => {
                if mode == Mode::Break || line.hard() {
                    return Ok(true);
                }
                if *line != Line::Soft {
                    has_pending_space = true;
                }
            }
            Node::LineSuffix(_) => has_line_suffix = true,
            Node::LineSuffixBoundary if has_line_suffix => return Ok(false),
            Node::BreakParent | Node::LineSuffixBoundary => {}
        }
    }
    Ok(false)
}

/// Printer state from Prettier's `document/printer/printer.js`.
struct Printer<'doc> {
    options: PrintOptions,
    position: f64,
    commands: Vec<Command<'doc>>,
    should_remeasure: bool,
    line_suffix: Vec<Command<'doc>>,
    group_mode_map: GroupModeMap,
    broken: HashSet<*const Node>,
    result: String,
}

/// `printDocToString` from Prettier's `document/printer/printer.js`.
///
/// # Errors
///
/// Returns an error for excessive nesting, an empty conditional group, or output
/// or indentation that cannot be represented in a string.
#[allow(clippy::too_many_lines)] // Keep the upstream command dispatch in one loop.
pub fn print_doc_to_string(doc: &Doc, options: PrintOptions) -> Result<String, PrintError> {
    if doc.depth() > MAX_DEPTH {
        return Err(PrintError::DepthLimit);
    }

    let mut printer = Printer {
        options,
        position: 0.0,
        commands: vec![Command {
            indent: Rc::default(),
            layout: Layout::new(Mode::Break, doc),
        }],
        should_remeasure: false,
        line_suffix: Vec::new(),
        group_mode_map: HashMap::new(),
        broken: propagate_breaks(doc),
        result: String::new(),
    };
    let new_line = match options.end_of_line {
        EndOfLine::Lf => "\n",
    };

    while let Some(command) = printer.commands.pop() {
        let Layout { mode, doc, .. } = command.layout;
        let indent = &command.indent;
        let node = doc.node();
        match node {
            Node::String(text) => {
                if !text.is_empty() {
                    write(&mut printer.result, text)?;
                    if !printer.commands.is_empty() {
                        printer.position += column_count(get_string_width(text));
                    }
                }
            }
            Node::Array(parts) => {
                printer.commands.extend(
                    parts
                        .iter()
                        .rev()
                        .map(|doc| command.with_layout(Layout::new(mode, doc))),
                );
            }
            Node::Indent(contents) => printer.commands.push(Command {
                indent: make_indent(indent, options)?,
                layout: Layout::new(mode, contents),
            }),
            Node::Align(alignment, contents) => printer.commands.push(Command {
                indent: make_align(indent, alignment, options)?,
                layout: Layout::new(mode, contents),
            }),
            Node::Trim => printer.position -= column_count(trim_indentation(&mut printer.result)),
            Node::Group { contents, options } => {
                let should_break =
                    options.should_break || printer.broken.contains(&std::ptr::from_ref(node));
                let layout = printer.print_group(mode, contents, options, should_break)?;
                printer.commands.push(command.with_layout(layout));
                if let Some(id) = options.id {
                    printer.group_mode_map.insert(id, layout.mode);
                }
            }
            Node::Fill(parts) => printer.print_fill(&command, parts)?,
            Node::IfBreak {
                contents: [broken, flat],
                group_id,
            } => {
                let group_mode =
                    group_id.map_or(Some(mode), |id| printer.group_mode_map.get(&id).copied());
                if let Some(group_mode) = group_mode {
                    let contents = if group_mode == Mode::Break {
                        broken
                    } else {
                        flat
                    };
                    if !matches!(contents.node(), Node::String(text) if text.is_empty()) {
                        printer
                            .commands
                            .push(command.with_layout(Layout::new(mode, contents)));
                    }
                }
            }
            Node::IndentIfBreak {
                contents,
                group_id,
                negate,
            } => {
                let group_mode =
                    group_id.map_or(Some(mode), |id| printer.group_mode_map.get(&id).copied());
                if let Some(group_mode) = group_mode {
                    let indent = if (group_mode == Mode::Break) == *negate {
                        Rc::clone(indent)
                    } else {
                        make_indent(indent, options)?
                    };
                    printer.commands.push(Command {
                        indent,
                        layout: Layout::new(mode, contents),
                    });
                }
            }
            Node::LineSuffix(contents) => {
                printer
                    .line_suffix
                    .push(command.with_layout(Layout::new(mode, contents)));
            }
            Node::LineSuffixBoundary => {
                static BOUNDARY_LINE: Doc = HARDLINE_WITHOUT_BREAK_PARENT;
                if !printer.line_suffix.is_empty() {
                    printer
                        .commands
                        .push(command.with_layout(Layout::new(mode, &BOUNDARY_LINE)));
                }
            }
            Node::Line(line) => {
                if mode == Mode::Flat && !line.hard() {
                    if *line != Line::Soft {
                        write(&mut printer.result, " ")?;
                        printer.position += 1.0;
                    }
                } else {
                    if mode == Mode::Flat {
                        printer.should_remeasure = true;
                    }
                    if !printer.line_suffix.is_empty() {
                        printer.commands.push(command);
                        printer.commands.extend(printer.line_suffix.drain(..).rev());
                    } else if *line == Line::Literal {
                        write(&mut printer.result, new_line)?;
                        printer.position = 0.0;
                        if let Some(root) = &indent.root {
                            write(&mut printer.result, &root.value)?;
                            printer.position = root.length;
                        }
                    } else {
                        trim_indentation(&mut printer.result);
                        write(&mut printer.result, new_line)?;
                        write(&mut printer.result, &indent.value)?;
                        printer.position = indent.length;
                    }
                }
            }
            Node::Label(_, contents) => printer
                .commands
                .push(command.with_layout(Layout::new(mode, contents))),
            Node::BreakParent => {}
        }

        if printer.commands.is_empty() && !printer.line_suffix.is_empty() {
            printer.commands.extend(printer.line_suffix.drain(..).rev());
        }
    }
    Ok(printer.result)
}

impl<'doc> Printer<'doc> {
    /// `printGroup` from Prettier's `document/printer/printer.js`.
    fn print_group(
        &mut self,
        mode: Mode,
        contents: &'doc Doc,
        options: &'doc GroupOptions,
        should_break: bool,
    ) -> Result<Layout<'doc>, PrintError> {
        if mode == Mode::Flat && !self.should_remeasure {
            let mode = if should_break {
                Mode::Break
            } else {
                Mode::Flat
            };
            return Ok(Layout::new(mode, contents));
        }

        self.should_remeasure = false;
        let remaining_width = self.options.print_width - self.position;
        let has_line_suffix = !self.line_suffix.is_empty();
        let fits_flat = |layout| {
            fits(
                vec![layout],
                &self.commands,
                remaining_width,
                has_line_suffix,
                &self.group_mode_map,
                false,
                &self.broken,
            )
        };

        let flat_command = Layout::new(Mode::Flat, contents);
        if !should_break && fits_flat(flat_command)? {
            return Ok(flat_command);
        }

        let Some(states) = &options.expanded_states else {
            return Ok(Layout::new(Mode::Break, contents));
        };

        let (last, earlier) = states.split_last().ok_or(PrintError::EmptyExpandedStates)?;
        if !should_break {
            for state in earlier.iter().skip(1) {
                let flat_command = Layout::new(Mode::Flat, state);
                if fits_flat(flat_command)? {
                    return Ok(flat_command);
                }
            }
        }

        Ok(Layout::new(Mode::Break, last))
    }

    /// The fill branch from Prettier's `document/printer/printer.js`.
    fn print_fill(
        &mut self,
        command: &Command<'doc>,
        parts: &'doc [Doc],
    ) -> Result<(), PrintError> {
        let remaining_width = self.options.print_width - self.position;
        let offset = command.layout.fill_offset;
        let [content, tail @ ..] = &parts[offset..] else {
            return Ok(());
        };
        let fits_flat = |layouts| {
            fits(
                layouts,
                &[],
                remaining_width,
                !self.line_suffix.is_empty(),
                &self.group_mode_map,
                true,
                &self.broken,
            )
        };
        let content_flat = Layout::new(Mode::Flat, content);
        let content_break = Layout::new(Mode::Break, content);
        let content_fits = fits_flat(vec![content_flat])?;

        let [whitespace, rest @ ..] = tail else {
            let layout = if content_fits {
                content_flat
            } else {
                content_break
            };
            self.commands.push(command.with_layout(layout));
            return Ok(());
        };

        let whitespace_flat = Layout::new(Mode::Flat, whitespace);
        let whitespace_break = Layout::new(Mode::Break, whitespace);
        let Some(second_content) = rest.first() else {
            let (whitespace, content) = if content_fits {
                (whitespace_flat, content_flat)
            } else {
                (whitespace_break, content_break)
            };
            self.commands.extend([
                command.with_layout(whitespace),
                command.with_layout(content),
            ]);
            return Ok(());
        };

        let remaining = Layout {
            fill_offset: offset + 2,
            ..command.layout
        };
        let first_and_second_fit = fits_flat(vec![
            Layout::new(Mode::Flat, second_content),
            whitespace_flat,
            content_flat,
        ])?;

        self.commands.push(command.with_layout(remaining));
        let (whitespace, content) = if first_and_second_fit {
            (whitespace_flat, content_flat)
        } else if content_fits {
            (whitespace_break, content_flat)
        } else {
            (whitespace_break, content_break)
        };
        self.commands.extend([
            command.with_layout(whitespace),
            command.with_layout(content),
        ]);
        Ok(())
    }
}
