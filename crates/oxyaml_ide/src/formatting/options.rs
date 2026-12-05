pub use oxyaml_settings::ProseWrap;

/// `trailingComma` values mapped by yls's `services/yamlFormatter.ts` for Prettier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrailingComma {
    None,
    #[default]
    All,
}

/// Formatter options. Defaults follow Prettier's `language-yaml/options.js` and `main/core-options.evaluate.js`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormatOptions {
    pub print_width: usize,
    pub tab_width: usize,
    pub single_quote: bool,
    pub preserve_quotes: bool,
    pub bracket_spacing: bool,
    pub prose_wrap: ProseWrap,
    pub trailing_comma: TrailingComma,
}

impl Default for FormatOptions {
    fn default() -> Self {
        Self {
            print_width: 80,
            tab_width: 2,
            single_quote: false,
            preserve_quotes: false,
            bracket_spacing: true,
            prose_wrap: ProseWrap::Preserve,
            trailing_comma: TrailingComma::All,
        }
    }
}
