//! Editor features over a document: diagnostics now; completion, hover, symbols, folding, selection, links,
//! anchors, rename, formatting, on-type formatting, code actions and code lens as the milestones add them.
//! Positions leave this crate as line and column in the negotiated encoding; inside, everything is bytes.

mod anchors;
pub mod code_actions;
pub mod code_lens;
pub mod commands;
pub mod completion;
pub mod cursor;
pub mod definition;
pub mod diagnostics;
pub mod doc_text;
pub mod edits;
pub mod folding;
pub mod formatting;
pub mod hover;
pub mod links;
pub mod messages;
pub mod on_type;
pub mod rename;
pub mod selection_ranges;
pub mod symbols;
mod yaml_scalar;
