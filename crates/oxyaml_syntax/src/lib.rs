//! YAML parsing: lossless tree with byte ranges, multi-document, YAML 1.1/1.2, custom tags; the `cst` module ports the eemeli/yaml lexer and CST parser; `LineIndex` for line/column and UTF-16 conversion.

pub mod cst;
mod line_index;

pub use line_index::{ColumnUnit, LineCol, LineIndex};
pub use text_size::{TextRange, TextSize};
