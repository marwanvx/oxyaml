//! Lossless concrete syntax tree: a faithful port of the eemeli/yaml 2.8.3 lexer and CST parser
//! (`src/parse/{lexer,parser,cst,line-counter}.ts`), the code yaml-language-server's parser is built on.
//!
//! Offsets are UTF-8 byte offsets into the source. The tree borrows the source text. The parser
//! never panics and never reports errors itself: bad input becomes `Node::Error` tokens, like upstream.

// The lexer and parser follow upstream function by function, with JS's signed offsets (-1 = "not found")
// as isize. Buffers are far below isize::MAX, so those casts cannot wrap; upstream's long state-machine
// functions stay long on purpose so they remain diffable against the original.
#![allow(
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::wildcard_imports
)]

mod lexer;
mod parser;
mod tokens;

pub use lexer::{BOM, DOCUMENT, FLOW_END, SCALAR};
pub(crate) use parser::parse_with_depth;
pub use parser::{ParseResult, line_pos, parse};
pub use tokens::*;

/// Borrows the temporary source tokens without composing a second document tree.
pub fn with_tokens<R>(text: &str, consume: impl FnOnce(&[Node<'_>]) -> R) -> R {
    let bump = bumpalo::Bump::new();
    consume(&parse(text, false, &bump).tokens)
}

/// Visits comment lexemes in source order without building a syntax tree.
pub fn visit_comments(text: &str, mut visit: impl FnMut(usize, &str)) {
    let mut offset = 0;
    lexer::Lexer::new(text, |ty, source| {
        if ty == Some(Ty::Comment) {
            visit(offset, source);
        }
        if !matches!(ty, Some(Ty::DocMode | Ty::FlowErrorEnd)) {
            offset += source.len();
        }
    })
    .lex();
}

/// `isInComment` (yls utils/yamlAstUtils.js), used for completion on schema modelines.
#[must_use]
pub fn is_in_comment(text: &str, offset: usize) -> bool {
    let bump = bumpalo::Bump::new();
    let cst = parse(text, false, &bump);
    let includes_offset = |token: &Tok<'_>| {
        token.ty == Ty::Comment
            && token.offset <= offset
            && offset <= token.offset + token.source.len()
    };
    for token in &cst.tokens {
        match token {
            Node::Source(token) if includes_offset(token) => return true,
            Node::Document(doc) => {
                let mut pending: Vec<_> = doc.value.as_deref().into_iter().collect();
                while let Some(node) = pending.pop() {
                    let items = match node {
                        Node::BlockMap(block) | Node::BlockSeq(block) => &block.items,
                        Node::Flow(flow) => &flow.items,
                        _ => continue,
                    };
                    for item in items {
                        if let Some(Node::Source(comment)) = item.value.as_deref()
                            && comment.ty == Ty::Comment
                            && doc.offset <= offset
                            && offset <= comment.offset + comment.source.len()
                        {
                            return true;
                        }
                        if item.sep.iter().flatten().any(includes_offset) {
                            return true;
                        }
                        if let Key::Node(key) = &item.key {
                            pending.push(&**key);
                        }
                        pending.extend(item.value.as_deref());
                    }
                }
            }
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top_types(src: &str) -> Vec<&'static str> {
        let bump = bumpalo::Bump::new();
        parse(src, false, &bump)
            .tokens
            .iter()
            .map(|n| match n {
                Node::Source(t) => t.ty.as_str(),
                Node::Document(_) => "document",
                Node::Directive { .. } => "directive",
                _ => "other",
            })
            .collect()
    }

    #[test]
    fn deep_nesting_parses_and_drops_without_stack_overflow() {
        for src in [
            "- ".repeat(100_000),
            "[".repeat(100_000),
            "a:\n".to_string() + &" - ".repeat(100_000),
        ] {
            let bump = bumpalo::Bump::new();
            let r = parse(&src, false, &bump);
            assert!(!r.tokens.is_empty());
            drop(r);
        }
    }

    #[test]
    fn depth_bound_falls_back_when_collection_keys_are_reparented() {
        let bump = bumpalo::Bump::new();
        for src in ["[a]: b", "? [a]: b"] {
            let (_, bound) = parse_with_depth(src, true, &bump);
            assert!(bound.is_none(), "{src}");
        }
    }

    #[test]
    fn bom_is_a_stream_level_token_and_offsets_are_bytes() {
        let bump = bumpalo::Bump::new();
        let r = parse("\u{FEFF}a: é\nb: 1\n", false, &bump);
        assert!(
            matches!(r.tokens.first(), Some(Node::Source(t)) if t.ty == Ty::ByteOrderMark && t.source.len() == 3)
        );
        let Some(Node::Document(d)) = r.tokens.get(1) else {
            panic!("document expected")
        };
        assert_eq!(d.offset, 3);
        let Some(Node::BlockMap(m)) = d.value.as_deref() else {
            panic!("block map expected")
        };
        // "é" is two bytes, so the second key starts at 3 + len("a: é\n").
        assert!(
            matches!(m.items.get(1).map(|i| &i.key), Some(Key::Node(k)) if matches!(&**k, Node::Scalar(s) if s.offset == 3 + "a: é\n".len()))
        );
    }

    #[test]
    fn crlf_is_one_newline_token_and_line_starts_follow_it() {
        let bump = bumpalo::Bump::new();
        let r = parse("a: 1\r\nb: 2\r\n", true, &bump);
        assert_eq!(r.line_starts, Some(vec![0, 6, 12]));
        assert_eq!(line_pos(&[0, 6, 12], 7), (2, 2));
        assert!(top_types("a: 1\r\n").contains(&"document"));
    }

    #[test]
    fn arbitrary_garbage_does_not_panic() {
        for src in [
            "\"",
            "'",
            "|",
            ">-2",
            "%",
            "---\t",
            "{ ? : , ]",
            "! <",
            "&",
            "*",
            "- \u{1F600}: \u{FEFF}",
            "a: |\n\t \n",
        ] {
            let bump = bumpalo::Bump::new();
            let _ = parse(src, true, &bump);
        }
    }
}
