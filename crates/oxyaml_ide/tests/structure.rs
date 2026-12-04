//! Document symbols, folding ranges and selection ranges over the broken corpus and a few multi-document files, one
//! snapshot per feature (UTF-16 positions). Equality with the oracle is checked by the parity harness (categories
//! symbols, folding, selection).

use std::fmt::Write;
use std::path::Path;

use oxyaml_ide::doc_text::{Document, Range};
use oxyaml_ide::folding::{FoldingRange, folding_ranges};
use oxyaml_ide::selection_ranges::selection_ranges;
use oxyaml_ide::symbols::{HierarchicalSymbol, flat_symbols, hierarchical_symbols};
use oxyaml_syntax::{ColumnUnit, LineCol, LineIndex, ParseOptions, ParsedFile, parse_with};

/// Multi-document and alias files (the broken corpus has none).
const MULTI: &[(&str, &str)] = &[
    (
        "two-documents",
        "a: 1\nb:\n  - x\n  - y: 2\n---\nc: [1, 2]\nd: \"s\"\n",
    ),
    ("empty-second-document", "a: 1\n---\n"),
    (
        "aliases",
        "base: &b\n  k: v\nuse: *b\n*b : 1\n? [a, b]\n: 0\n200: ok\n",
    ),
    (
        "block-scalar-and-flow",
        "t: |\n  line1\n  line2\nf: {a: 1, b: [x, y]}\n",
    ),
];

fn corpus() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/corpus/broken");
    let mut files: Vec<_> = std::fs::read_dir(&root)
        .expect("corpus directory")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "yaml"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no corpus files");
    let mut all: Vec<(String, String)> = files
        .iter()
        .map(|p| {
            (
                p.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("file")
                    .to_owned(),
                std::fs::read_to_string(p).expect("utf-8 corpus file"),
            )
        })
        .collect();
    all.extend(
        MULTI
            .iter()
            .map(|(n, t)| ((*n).to_owned(), (*t).to_owned())),
    );
    all
}

fn each(mut f: impl FnMut(&str, &mut String, &ParsedFile, Document<'_>, &str)) -> String {
    let mut out = String::new();
    for (name, text) in corpus() {
        let file = parse_with(&text, &ParseOptions::default(), Some(&text));
        let index = LineIndex::new(&text);
        let doc = Document {
            text: &text,
            line_index: &index,
            unit: ColumnUnit::Utf16,
        };
        let _ = writeln!(out, "== {name}");
        f(&name, &mut out, &file, doc, &text);
    }
    out
}

fn show(range: Range) -> String {
    format!(
        "{}:{}-{}:{}",
        range.start.line, range.start.col, range.end.line, range.end.col
    )
}

fn tree(out: &mut String, symbols: &[HierarchicalSymbol], depth: usize) {
    for s in symbols {
        let _ = writeln!(
            out,
            "{}{} kind={} {} sel={} detail={:?}",
            "  ".repeat(depth),
            s.name,
            s.kind as u8,
            show(s.range),
            show(s.selection_range),
            s.detail
        );
        tree(out, &s.children, depth + 1);
    }
}

fn snapshot(name: &str, body: &str) {
    insta::with_settings!({ snapshot_path => "snapshots", prepend_module_to_snapshot => false, omit_expression => true }, {
        insta::assert_snapshot!(name, body);
    });
}

#[test]
fn hierarchical_symbols_snapshot() {
    let body =
        each(
            |_, out, file, doc, _| match hierarchical_symbols(file, doc, 5000, &|| false) {
                Some(found) => tree(out, &found.symbols, 0),
                None => out.push_str("null\n"),
            },
        );
    snapshot("symbols_hierarchical", &body);
}

#[test]
fn flat_symbols_snapshot() {
    let body = each(
        |_, out, file, doc, _| match flat_symbols(file, doc, 5000, &|| false) {
            Some(found) => {
                for s in &found.symbols {
                    let _ = writeln!(
                        out,
                        "{} kind={} {} container={:?}",
                        s.name,
                        s.kind as u8,
                        show(s.range),
                        s.container_name
                    );
                }
            }
            None => out.push_str("null\n"),
        },
    );
    snapshot("symbols_flat", &body);
}

#[test]
fn symbol_limit_counts_per_document_root_breadth_first() {
    let text = "a:\n  b: 1\n  c: 2\nd: 3\n---\ne: 4\n";
    let file = parse_with(text, &ParseOptions::default(), Some(text));
    let index = LineIndex::new(text);
    let doc = Document {
        text,
        line_index: &index,
        unit: ColumnUnit::Utf16,
    };
    let found = hierarchical_symbols(&file, doc, 2, &|| false).expect("symbols");
    let names: Vec<_> = found.symbols.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        ["a", "d", "e"],
        "two of the first root, one of the second"
    );
    assert!(found.limit_exceeded);
    assert!(
        found.symbols[0].children.is_empty(),
        "the limit was spent on the first level"
    );
}

#[test]
fn folding_snapshot() {
    let body =
        each(
            |_, out, file, doc, _| match folding_ranges(file, doc, 5000, false, &|| false) {
                Ok(Some((ranges, _))) => {
                    for range in ranges {
                        let FoldingRange::Structure(r) = range else {
                            panic!("region folding is disabled");
                        };
                        let _ = writeln!(
                            out,
                            "{}:{}-{}:{}",
                            r.start.line, r.start.col, r.end.line, r.end.col
                        );
                    }
                }
                Ok(None) => out.push_str("cancelled\n"),
                Err(e) => {
                    let _ = writeln!(out, "error: {}", e.message());
                }
            },
        );
    snapshot("folding", &body);
}

#[test]
fn selection_snapshot() {
    let body = each(|_, out, file, doc, text| {
        let last = u32::try_from(text.lines().count().saturating_sub(1)).unwrap_or(0);
        let positions = [
            LineCol { line: 0, col: 0 },
            LineCol { line: 0, col: 3 },
            LineCol { line: 1, col: 4 },
            LineCol { line: last, col: 2 },
            LineCol {
                line: last + 5,
                col: 0,
            },
        ];
        let chains = selection_ranges(file, doc, &positions, &|| false).expect("not cancelled");
        for (p, chain) in positions.iter().zip(chains) {
            let shown: Vec<_> = chain.iter().map(|r| show(*r)).collect();
            let _ = writeln!(out, "{}:{} {}", p.line, p.col, shown.join(" > "));
        }
    });
    snapshot("selection", &body);
}
