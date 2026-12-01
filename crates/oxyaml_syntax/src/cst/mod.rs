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
pub use parser::{ParseResult, line_pos, parse};
pub use tokens::*;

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
