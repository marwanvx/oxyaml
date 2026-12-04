//! Settings model shared by the server and the CLI: every `yaml.*`, `http.*` and editor setting the server accepts, with defaults, plus `.oxyaml.toml` parsing.
//!
//! [`Settings`] is the effective state; [`Settings::apply`] folds the four configuration
//! [`Sections`] a client sends into it exactly the way yaml-language-server's `setConfiguration`
//! does (its quirks are listed on `apply`). [`Settings::from_toml`] applies the same rules to CLI configuration.

mod js;
mod settings;

pub use settings::{
    FlowStyle, FoldingSettings, FormatSettings, HttpSettings, ProseWrap, SchemaAssociation,
    Sections, Settings, StoreSettings, StyleSettings, SuggestSettings, YamlVersion,
};
