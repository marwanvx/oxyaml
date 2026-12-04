//! One compact snapshot of the composed document model per file of tools/corpus/broken and tools/corpus/unicode.
//! The values are checked against the oracle by tools/syntax-diff (mode doc); the snapshots catch unintended changes.

use std::fmt::Write;
use std::path::Path;

use oxyaml_syntax::{Node, NodeKind, ParseOptions, ScalarValue, YamlDocument, parse};

fn value(v: &ScalarValue) -> String {
    match v {
        ScalarValue::Null => "null".to_owned(),
        ScalarValue::Undefined => "undefined".to_owned(),
        ScalarValue::Bool(b) => b.to_string(),
        ScalarValue::Number(n) => format!("{n:?}"),
        ScalarValue::String(s) => format!("{s:?}"),
        ScalarValue::LoneSurrogateString(u) => format!("lone{u:04x?}"),
        ScalarValue::Binary(b) => format!("binary({} bytes)", b.len()),
        ScalarValue::Timestamp(t) => format!("date({t})"),
        ScalarValue::MergeKey => "merge".to_owned(),
    }
}

fn meta(out: &mut String, n: &Node) {
    let r = &n.range;
    let _ = write!(
        out,
        " [{}..{}..{}]",
        usize::from(r.start),
        usize::from(r.value_end),
        usize::from(r.end)
    );
    if let Some(t) = &n.tag {
        let _ = write!(out, " tag={t}");
    }
    if let Some(a) = &n.anchor {
        let _ = write!(out, " &{}", a.name);
    }
    if let Some(c) = &n.comment_before {
        let _ = write!(out, " before={c:?}");
    }
    if let Some(c) = &n.comment {
        let _ = write!(out, " comment={c:?}");
    }
}

fn node(out: &mut String, n: &Node, depth: usize) {
    let pad = "  ".repeat(depth);
    out.push_str(&pad);
    match &n.kind {
        NodeKind::Scalar(s) => {
            let _ = write!(out, "{:?} {}", s.style, value(&s.value));
            meta(out, n);
            out.push('\n');
        }
        NodeKind::Alias(a) => {
            let _ = write!(out, "*{}", a.source);
            meta(out, n);
            out.push('\n');
        }
        NodeKind::Map(m) => {
            out.push_str(if m.flow { "flow-map" } else { "map" });
            meta(out, n);
            out.push('\n');
            for p in &m.items {
                node(out, &p.key, depth + 1);
                out.push_str(&pad);
                out.push_str("  :\n");
                if let Some(v) = &p.value {
                    node(out, v, depth + 2);
                }
            }
        }
        NodeKind::Seq(s) => {
            out.push_str(if s.flow { "flow-seq" } else { "seq" });
            meta(out, n);
            out.push('\n');
            for i in &s.items {
                node(out, i, depth + 1);
            }
        }
        NodeKind::PairSeq(s) => {
            out.push_str("pairs");
            meta(out, n);
            out.push('\n');
            for p in &s.items {
                node(out, &p.key, depth + 1);
                if let Some(v) = &p.value {
                    node(out, v, depth + 2);
                }
            }
        }
    }
}

fn render(doc: &YamlDocument) -> String {
    let mut out = String::new();
    let r = &doc.range;
    let _ = writeln!(
        out,
        "doc [{}..{}..{}]",
        usize::from(r.start),
        usize::from(r.value_end),
        usize::from(r.end)
    );
    for e in &doc.errors {
        let _ = writeln!(out, "error {} {:?} {}", e.code.as_str(), e.range, e.message);
    }
    for e in &doc.warnings {
        let _ = writeln!(
            out,
            "warning {} {:?} {}",
            e.code.as_str(),
            e.range,
            e.message
        );
    }
    if let Some(c) = &doc.comment_before {
        let _ = writeln!(out, "commentBefore {c:?}");
    }
    if let Some(c) = &doc.comment {
        let _ = writeln!(out, "comment {c:?}");
    }
    if let Some(n) = &doc.contents {
        node(&mut out, n, 1);
    }
    out
}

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
        let parsed = parse(&text, &ParseOptions::default());
        let body: String = parsed
            .documents
            .iter()
            .map(|doc| render(doc))
            .collect::<Vec<_>>()
            .join("---\n");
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
