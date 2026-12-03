use oxyaml_syntax::{ComposerOptions, ErrorCode, YamlError, with_composed_cst};

use super::context::Context;
use super::factories::create_root;
use super::transforms::transform_documents;
use super::{Ast, ParseOptions, Position};

/// yaml-unist-parser's `yaml-syntax-error.ts`, plus errors from the AST transforms.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct YamlSyntaxError {
    pub code: Option<ErrorCode>,
    pub source_text: String,
    pub position: Position,
    pub message: String,
}

impl YamlSyntaxError {
    fn from_composer(context: &Context<'_>, error: &YamlError) -> Self {
        Self {
            code: Some(error.code),
            source_text: context.text.to_owned(),
            position: context.transform_range(error.range.start().into(), error.range.end().into()),
            message: error.message.clone(),
        }
    }

    pub(super) fn transform(
        context: &Context<'_>,
        byte: usize,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code: None,
            source_text: context.text.to_owned(),
            position: context.transform_range(byte, byte),
            message: message.into(),
        }
    }
}

/// Prettier's `parser-yaml.js` uses yaml-unist-parser with duplicate keys allowed.
///
/// # Errors
/// Returns the first composer error, or a transform error when the composed and concrete trees
/// cannot be paired.
pub fn parse(text: &str) -> Result<Ast, YamlSyntaxError> {
    parse_with(text, ParseOptions { unique_keys: false })
}

/// yaml-unist-parser's `parse.ts`.
///
/// # Errors
/// Returns the first composer or transform error.
pub fn parse_with(text: &str, options: ParseOptions) -> Result<Ast, YamlSyntaxError> {
    let options = ComposerOptions {
        strict: true,
        unique_keys: options.unique_keys,
        merge: Some(true),
    };
    with_composed_cst(text, options, |parsed, documents| {
        let lines = parsed
            .line_index()
            .unwrap_or_else(|| oxyaml_syntax::LineIndex::new(text));
        let mut context = Context::new(text, lines);
        for document in &documents {
            if let Some(error) = document.errors.first() {
                return Err(YamlSyntaxError::from_composer(&context, error));
            }
        }
        let children = transform_documents(&documents, &parsed.tokens, &mut context)?;
        // The extracted comment tokens are disjoint, so source order is the upstream comparator's order.
        let mut comments = std::mem::take(&mut context.comments);
        comments.sort_by_key(|&id| context.position(id).start.offset);

        let position = context.transform_range(0, text.len());
        let root = create_root(&mut context, position, children, comments);
        let mut ast = context.finish(root);
        attach_comments(&mut ast);
        update_positions(&mut ast);
        Ok(ast)
    })
    .map_err(|error| YamlSyntaxError {
        code: Some(ErrorCode::ResourceExhaustion),
        source_text: text.to_owned(),
        position: Position::default(),
        message: error.to_string(),
    })?
}

/// yaml-unist-parser's `attach.ts` call site for M4 1.1b.3.
fn attach_comments(_ast: &mut Ast) {}

/// yaml-unist-parser's `utils/update-positions.ts` call site for M4 1.1b.3.
fn update_positions(_ast: &mut Ast) {}
