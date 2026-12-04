//! Where oxyaml's AST conversion deliberately differs from yls's (docs/DIFFERENCES.md #9 and #10).

use oxyaml_syntax::ast::MAX_AST_NODES;
use oxyaml_syntax::{Ast, ParseOptions, parse_with};

fn ast_of(text: &str) -> Ast {
    parse_with(text, &ParseOptions::default(), Some(text))
        .documents
        .remove(0)
        .ast
        .clone()
}

/// Runs `f` on a thread with the stack the server's workers have.
fn big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(f)
        .expect("spawn")
        .join()
        .expect("no panic")
}

#[test]
fn alias_cycle_that_overflows_the_js_stack_in_yls_is_converted_and_capped() {
    big_stack(|| {
        // yls's convertAST throws RangeError here (and parse() with it); a nested cycle must not overflow either
        for text in ["&a {k: [{j: *a}]}\n", "&a [[[[[[[[[[[[*a]]]]]]]]]]]]\n"] {
            let ast = ast_of(text);
            assert!(
                ast.len() > 1000 && ast.len() < 100_000,
                "{} nodes",
                ast.len()
            );
        }
    });
}

#[test]
fn bomb_of_many_aliases_is_capped() {
    big_stack(|| {
        let items = vec!["1"; 300].join(",");
        let aliases = vec!["*x"; 12_000].join(",");
        let ast = ast_of(&format!("x: &x [{items}]\ny: [{aliases}]\n"));
        assert!(ast.len() >= MAX_AST_NODES && ast.len() < MAX_AST_NODES + 1000);
    });
}
