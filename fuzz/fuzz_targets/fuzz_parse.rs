//! Fuzz target: arbitrary bytes through parse -> compose -> AST, then a bounded walk of every document's AST.
//!
//! The first byte picks the options (YAML 1.1 or 1.2, with or without custom tags); the rest is the text
//! (valid UTF-8 as is, otherwise lossy). Any panic, overflow or hang is a finding.
#![no_main]

use libfuzzer_sys::fuzz_target;
use oxyaml_syntax::{
    AstKind, ColumnUnit, LineIndex, ParseOptions, TextSize, Version, parse, parse_with,
};

const CUSTOM_TAGS: [&str; 7] = [
    "!Ref",
    "!Sub scalar",
    "!Join sequence:string",
    "!Map mapping:object",
    "!Num scalar:number",
    "!Flag scalar:boolean",
    "!bad nonsense",
];

/// At most this many nodes get the more expensive checks per document (`key_path` is linear in array length).
const SAMPLE_NODES: usize = 64;

fn options(selector: u8) -> ParseOptions {
    let version = if selector & 1 == 0 { Version::V1_2 } else { Version::V1_1 };
    let tags: &[&str] = if selector & 2 == 0 { &[] } else { &CUSTOM_TAGS };
    ParseOptions::from_settings(version, tags)
}

fuzz_target!(|data: &[u8]| {
    let Some((&selector, rest)) = data.split_first() else {
        return;
    };
    let text = String::from_utf8_lossy(rest);
    let text: &str = &text;
    let options = options(selector);

    // The second entry point yls uses for an open document; `document` is the text itself or a whitespace-only original.
    let parsed = parse_with(text, &options, Some(if selector & 4 == 0 { text } else { "" }));
    let plain = parse(text, &options);
    assert_eq!(parsed.documents.len(), plain.documents.len());

    let lines = LineIndex::new(text);
    let len = u32::try_from(text.len()).unwrap_or(u32::MAX);
    for document in &parsed.documents {
        let ast = &document.ast;
        let Some(root) = ast.root() else { continue };

        // Visit every node of the arena once (`Ast::visit` walks a node shared by alias expansion once per parent, so
        // its work is not bounded by the arena size); the arena must be consistent (children and parents in range).
        let mut sampled = Vec::new();
        for (visited, id) in ast.ids().enumerate() {
            if visited < SAMPLE_NODES || visited % 97 == 0 {
                sampled.push(id);
            }
            let node = ast.node(id);
            let _ = node.type_name();
            let _ = node.range();
            if let Some(parent) = node.parent {
                let _ = ast.node(parent);
            }
            for child in ast.children(id) {
                let _ = ast.node(child);
            }
        }
        assert!(ast.contains(root, ast.node(root).offset, true));

        for &id in sampled.iter().take(SAMPLE_NODES * 2) {
            let node = ast.node(id);
            let _ = ast.key_path(id);
            let _ = ast.children(id).count();

            // Position conversions of the node range, in both column units.
            let range = node.range();
            for unit in [ColumnUnit::Utf8, ColumnUnit::Utf16] {
                for at in [range.start(), range.end()] {
                    let pos = lines.line_col(text, at, unit);
                    let back = lines.offset(text, pos, unit);
                    assert!(u32::from(back) <= len);
                }
            }
            let _ = ast.find_node_at_offset(root, node.offset, true);
        }

        // A few offsets across the text, including past the end.
        for at in [0, len / 3, len / 2, len.saturating_sub(1), len, len.saturating_add(5)] {
            let at = TextSize::new(at);
            let _ = ast.node_from_offset(at, false);
            let _ = ast.node_from_offset(at, true);
            let _ = ast.node_from_offset_end_inclusive(at);
        }

        // TODO(tasks 3.2-3.4): document symbols, folding ranges and selection ranges run here once they exist.
    }
});
