use std::fs;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use oxyaml_syntax::{ParseOptions, parse_edited, parse_with};

fn check(text: &str, options: &ParseOptions) -> usize {
    let before = Arc::new(parse_with(text, options, Some(text)));
    let mut random = 0x7d8b_0133_u32;
    let mut reused = 0;
    for replacement in ["", "x", "🌿", "42", "\r\n", "\n---\n", "[", "%YAML 1.1"] {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let mut start = random as usize % (text.len() + 1);
        while !text.is_char_boundary(start) {
            start -= 1;
        }
        let mut end = (start + (random >> 24) as usize % 12).min(text.len());
        while !text.is_char_boundary(end) {
            end += 1;
        }
        let mut edited = text.to_owned();
        edited.replace_range(start..end, replacement);
        let actual = parse_edited(Arc::clone(&before), text, &edited, options, start..end);
        let expected = parse_with(&edited, options, Some(&edited));
        assert!(
            actual == expected || format!("{actual:?}") == format!("{expected:?}"),
            "incremental parse diverged for {start}..{end} → {replacement:?}: {text:?}"
        );
        if let (Some(a), Some(b)) = (before.documents.first(), actual.documents.first()) {
            reused += usize::from(Arc::ptr_eq(a, b));
        }
    }
    reused
}

#[test]
fn corpus_subset_matches_full_parse() {
    for subdir in ["smoke", "broken", "unicode"] {
        check_directory(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tools/corpus")
                .join(subdir),
        );
    }
    assert!(
        check(
            "a: 1\n---\nlabel: 🌿\na: 2\n---\ntext: \"with unicode 中文\"\nb: 3",
            &ParseOptions::default(),
        ) > 0
    );
}

#[test]
#[ignore = "requires tools/corpus/data"]
fn full_corpus_matches_full_parse() {
    check_directory(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/corpus/data"));
}

fn check_directory(root: &Path) {
    fn walk(path: &Path) -> usize {
        let mut count = 0;
        for entry in fs::read_dir(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())) {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            let path = entry.path();
            if kind.is_dir() {
                count += walk(&path);
            } else if kind.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| {
                        ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml")
                    })
            {
                let text =
                    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                check(&text, &ParseOptions::default());
                count += 1;
            }
        }
        count
    }
    assert!(walk(root) > 0, "missing YAML files in {}", root.display());
}

fn edit(text: &str, needle: &str, replacement: &str) -> (String, Range<usize>) {
    let start = text.find(needle).unwrap();
    let range = start..start + needle.len();
    let mut edited = text.to_owned();
    edited.replace_range(range.clone(), replacement);
    (edited, range)
}

#[test]
fn shifts_complete_trees_after_an_edit() {
    let text = "prefix: yes\r\n---\r\na: 12\r\n---\r\nb: &v {🌿: 2}\r\nc: *v\r\n---\r\nerror: [x";
    let options = ParseOptions::default();
    let before = Arc::new(parse_with(text, &options, Some(text)));
    for replacement in ["100 # comment", "0", "34"] {
        let (edited, range) = edit(text, "12", replacement);
        let actual = parse_edited(Arc::clone(&before), text, &edited, &options, range);
        assert_eq!(actual, parse_with(&edited, &options, Some(&edited)));
        assert!(
            Arc::ptr_eq(&before.documents[0], &actual.documents[0]),
            "replacement {replacement:?}, before {:?}, after {:?}",
            before.documents.iter().map(|d| d.range).collect::<Vec<_>>(),
            actual.documents.iter().map(|d| d.range).collect::<Vec<_>>()
        );
        assert_eq!(
            Arc::ptr_eq(&before.documents[2], &actual.documents[2]),
            replacement.len() == 2
        );
    }
}

#[test]
fn uses_full_parse_for_ambiguous_edits() {
    let options = ParseOptions::default();
    for (text, needle, replacement) in [
        ("a: 1\n---\nb: 2\n", "---", "..."),
        ("a: 1\n---\nb: 2", "b: 2", "%YAML 1.1\n---\nb: 3"),
        ("a: 1\n---\nb: 2", "2", "2\n"),
        ("a: 1\n---\nb: [x,\n    y]\n", "y", "q"),
        ("a: 1\n---\nb: |\n  string\n", "string", "other"),
        ("a: 1\n---\nb: [x\n", "x", "x]"),
        ("a: 1\n---\nb: 2\n", "2", "["),
    ] {
        let before = Arc::new(parse_with(text, &options, Some(text)));
        let (edited, range) = edit(text, needle, replacement);
        let actual = parse_edited(Arc::clone(&before), text, &edited, &options, range);
        assert_eq!(actual, parse_with(&edited, &options, Some(&edited)));
        assert!(!Arc::ptr_eq(&before.documents[0], &actual.documents[0]));
    }
}

#[test]
fn previous_unclosed_quote_can_depend_on_a_later_document() {
    let text = "a: \"open\n---\nx: 1\n---\nb: \"close\"\nc: 2";
    let options = ParseOptions::default();
    let before = Arc::new(parse_with(text, &options, Some(text)));
    assert_eq!(before.documents.len(), 3);
    assert_ne!(before.documents[0].errors, []);
    let (edited, range) = edit(text, "\"close\"", "plain");
    let actual = parse_edited(before, text, &edited, &options, range);
    assert_eq!(actual, parse_with(&edited, &options, Some(&edited)));
}

/// Multi-document streams built from the corpus, so most edits take the fast path; tricky replacements
/// (indicators, quotes, block scalars, markers, directives, tabs, CR) must still match a full parse.
fn stress(texts: &[String], edits_per_stream: usize) -> (usize, usize) {
    const REPLACEMENTS: &[&str] = &[
        "",
        "x",
        " ",
        "\t",
        "\r",
        "\n",
        "\r\n",
        ":",
        ": ",
        "- ",
        "#",
        " #c",
        "\"",
        "'",
        "|",
        ">-",
        "&a ",
        "*a",
        "!!str ",
        "{",
        "}",
        "[",
        "]",
        ",",
        "?",
        "---",
        "...",
        "\n---\n",
        "\n...\n",
        "%YAML 1.1\n",
        "\u{feff}",
        "🌿",
        "\\",
        "  ",
        "\n  - b\n",
    ];
    let options = ParseOptions::default();
    let mut random = 0x2545_f491_u32;
    let (mut total, mut reused) = (0, 0);
    for chunk in texts.chunks(3) {
        let text = chunk.join("\n---\n");
        let before = Arc::new(parse_with(&text, &options, Some(&text)));
        for _ in 0..edits_per_stream {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            let replacement = REPLACEMENTS[random as usize % REPLACEMENTS.len()];
            let mut start = (random >> 7) as usize % (text.len() + 1);
            while !text.is_char_boundary(start) {
                start -= 1;
            }
            let mut end = (start + (random >> 27) as usize % 6).min(text.len());
            while !text.is_char_boundary(end) {
                end += 1;
            }
            let mut edited = text.clone();
            edited.replace_range(start..end, replacement);
            let actual = parse_edited(Arc::clone(&before), &text, &edited, &options, start..end);
            let expected = parse_with(&edited, &options, Some(&edited));
            assert!(
                actual == expected || format!("{actual:?}") == format!("{expected:?}"),
                "incremental parse diverged for {start}..{end} → {replacement:?} in {text:?}"
            );
            total += 1;
            let unchanged = before
                .documents
                .iter()
                .filter(|d| actual.documents.iter().any(|a| Arc::ptr_eq(a, d)))
                .count();
            reused += usize::from(unchanged > 0);
        }
    }
    (total, reused)
}

fn yaml_files(root: &Path, out: &mut Vec<String>) {
    let mut entries: Vec<_> = fs::read_dir(root)
        .unwrap_or_else(|e| panic!("{}: {e}", root.display()))
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            yaml_files(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"))
        {
            if let Ok(text) = fs::read_to_string(&path) {
                out.push(text);
            }
        }
    }
}

#[test]
fn multi_document_edits_match_full_parse() {
    let mut texts = Vec::new();
    for subdir in ["smoke", "broken", "unicode"] {
        yaml_files(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tools/corpus")
                .join(subdir),
            &mut texts,
        );
    }
    let (total, reused) = stress(&texts, 60);
    assert!(
        reused * 20 > total,
        "fast path taken for only {reused} of {total} edits"
    );
}

#[test]
#[ignore = "requires tools/corpus/data"]
fn multi_document_edits_match_full_parse_on_full_corpus() {
    let mut texts = Vec::new();
    yaml_files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/corpus/data"),
        &mut texts,
    );
    let (total, reused) = stress(&texts, 40);
    eprintln!("{reused} of {total} edits reused unchanged documents");
}
