//! Prettier 3.10.1 document builders and printer.
mod builders;
mod indent;
mod print_result;
mod printer;
mod trim_indentation;
mod utilities;
mod width;
mod width_data;

pub use builders::*;
pub use printer::{EndOfLine, PrintOptions, print_doc_to_string};
pub use utilities::replace_end_of_line;

/// V8's maximum string length on the oracle's 64-bit Node build.
pub(super) const MAX_STRING_LENGTH: usize = (1 << 29) - 24;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PrintError {
    #[error("formatting document exceeds the maximum nesting depth")]
    DepthLimit,
    #[error("conditional group has no expanded states")]
    EmptyExpandedStates,
    #[error("formatting output or indentation exceeds string capacity")]
    OutputTooLarge,
}
