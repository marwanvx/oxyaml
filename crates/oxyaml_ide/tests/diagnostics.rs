//! The diagnostics pipeline over the hand-written corpus sets: one snapshot per file with what the language server
//! publishes (UTF-16 positions). Equality with the oracle is checked by the parity harness (category diagnostics).

use std::fmt::Write;
use std::path::Path;

use oxyaml_ide::diagnostics::{Document, FileSchemas, StyleOptions, diagnostics};
use oxyaml_syntax::{ColumnUnit, LineIndex, ParseOptions, parse_with};

fn snapshots(dir: &str) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/corpus")
        .join(dir);
    let mut files: Vec<_> = std::fs::read_dir(&root)
        .expect("corpus directory")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "yaml"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no corpus files in {}", root.display());
    for path in files {
        let text = std::fs::read_to_string(&path).expect("utf-8 corpus file");
        let index = LineIndex::new(&text);
        let file = parse_with(&text, &ParseOptions::default(), Some(&text));
        let found = diagnostics(
            Document {
                text: &text,
                line_index: &index,
                unit: ColumnUnit::Utf16,
            },
            &ParseOptions::default(),
            &file,
            &FileSchemas::default(),
            StyleOptions::default(),
        );
        let mut body = String::new();
        for d in &found {
            let _ = writeln!(
                body,
                "{}:{}-{}:{} {:?} code={} tags={:?} {}",
                d.range.start.line,
                d.range.start.col,
                d.range.end.line,
                d.range.end.col,
                d.severity,
                d.code,
                d.tags,
                d.message
            );
        }
        let name = format!(
            "{dir}_{}",
            path.file_stem().and_then(|s| s.to_str()).unwrap_or("file")
        );
        insta::with_settings!({ snapshot_path => "snapshots", prepend_module_to_snapshot => false, omit_expression => true }, {
            insta::assert_snapshot!(name, body);
        });
    }
}

#[test]
fn broken_corpus() {
    snapshots("broken");
}

#[test]
fn unicode_corpus() {
    snapshots("unicode");
}

/// `line:col message` for each diagnostic in `text`.
fn messages(text: &str) -> Vec<String> {
    let index = LineIndex::new(text);
    let file = parse_with(text, &ParseOptions::default(), Some(text));
    diagnostics(
        Document {
            text,
            line_index: &index,
            unit: ColumnUnit::Utf16,
        },
        &ParseOptions::default(),
        &file,
        &FileSchemas::default(),
        StyleOptions::default(),
    )
    .iter()
    .map(|d| format!("{}:{} {}", d.range.start.line, d.range.start.col, d.message))
    .collect()
}

#[test]
fn integer_keys_past_2_pow_53_are_compared_exactly() {
    // yls#1145: both keys round to the same f64
    assert_eq!(
        messages("123456789012345671: 1\n123456789012345672: 2\n"),
        Vec::<String>::new()
    );
    assert_eq!(
        messages("123456789012345671: 1\n0x1b69b4ba630f347: 2\n"),
        ["1:0 Map keys must be unique"]
    );
}

#[test]
fn flow_collection_keys_on_following_lines_are_map_entries() {
    // yls#1216, eemeli/yaml#700
    for doc in [
        "foo:\n  { bar: 1 }: 1\n  { bar: 2 }: 1\n",
        "1: 2\n\n[3]: 4\n",
        "1: 2\n# c\n[3]: 4\n",
    ] {
        assert_eq!(messages(doc), Vec::<String>::new(), "{doc:?}");
    }
}
