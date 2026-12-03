//! Port of `compose/compose-doc.js`.

use super::compose_node::{compose_empty_node, compose_node};
use super::resolve_end::resolve_end;
use super::resolve_props::{Next, PropsOpts, resolve_props};
use super::{Ctx, Pos, Profile, Sink, Thrown, node_offset};
use crate::cst::{self, Ty};
use crate::doc::{Directives, YamlDocument};
use crate::errors::{self, ErrorCode};
use crate::nodes::NodeRange;
use crate::schema::Schema;

/// `composeDoc(options, directives, { offset, start, value, end }, onError)`. `stream` is the composer's
/// stream-level directives, which `new Document` advances with `atDocument()`.
pub(crate) fn compose_doc(
    profile: Profile<'_>,
    stream: &mut Directives,
    token: &cst::Document<'_>,
    sink: &mut Sink<'_>,
    max_depth: usize,
) -> YamlDocument {
    let mut directives = stream.at_document();
    // new Document(): the version of an explicit %YAML directive wins over the option; the schema follows it.
    let version = if directives.yaml.explicit {
        directives.yaml.version
    } else {
        profile.settings.version
    };
    directives.yaml.version = version;
    let mut ctx = Ctx {
        at_key: false,
        at_root: true,
        directives: directives.clone(),
        schema: Schema::with_options(
            version,
            &profile.settings.custom_tags,
            profile.yls,
            profile.options.merge,
        ),
        options: profile.options,
        keep_scalar_source: !profile.yls,
        depth: 0,
        max_depth,
    };
    let value = token.value.as_deref();
    let end = token.end.as_deref();
    let props = resolve_props(
        &token.start,
        &PropsOpts {
            flow: None,
            indicator: Ty::DocStart,
            next: value
                .map(Next::of_node)
                .or_else(|| end.and_then(<[_]>::first).map(Next::of_tok)),
            offset: token.offset,
            parent_indent: 0,
            start_on_newline: true,
        },
        sink,
    );
    if props.found.is_some() {
        directives.doc_start = true;
        if matches!(value, Some(cst::Node::BlockMap(_) | cst::Node::BlockSeq(_)))
            && !props.has_newline
        {
            sink.error(
                Pos::At(props.end),
                ErrorCode::MissingChar,
                errors::BLOCK_ON_DOC_START_LINE,
            );
        }
    }
    let contents = match value {
        Some(v) => match compose_node(&mut ctx, v, &props, sink) {
            Ok(n) => n,
            // Upstream lets a scalar-level JS exception escape the composer (yls then publishes nothing for the
            // file); here it becomes one error on the value and an empty node.
            Err(Thrown(message)) => {
                sink.error(Pos::node(v), ErrorCode::ResourceExhaustion, message);
                compose_empty_node(&mut ctx, node_offset(v), None, None, &props, sink)
            }
        },
        None => compose_empty_node(&mut ctx, props.end, Some(&token.start), None, &props, sink),
    };
    let content_end = contents.range.end_usize();
    let (comment, re_end) = resolve_end(end, content_end, false, sink);
    YamlDocument {
        contents: Some(contents),
        errors: Vec::new(),
        warnings: Vec::new(),
        directives,
        range: NodeRange::new(token.offset, content_end, re_end),
        comment: if comment.is_empty() {
            None
        } else {
            Some(comment)
        },
        comment_before: None,
        header_comments: Vec::new(),
        ast: crate::ast::Ast::default(),
    }
}
