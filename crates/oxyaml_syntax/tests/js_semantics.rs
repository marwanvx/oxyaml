//! Cases where eemeli/yaml's behaviour comes from JavaScript itself (verified against the oracle with node).

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use oxyaml_syntax::{ErrorCode, Node, NodeKind, ParseOptions, ScalarValue, YamlDocument, parse};

fn doc(text: &str) -> YamlDocument {
    std::sync::Arc::unwrap_or_clone(parse(text, &ParseOptions::default()).documents.remove(0))
}

fn duplicate_errors(text: &str) -> usize {
    doc(text)
        .errors
        .iter()
        .filter(|e| e.code == ErrorCode::DuplicateKey)
        .count()
}

fn scalar(n: &Node) -> &ScalarValue {
    match &n.kind {
        NodeKind::Scalar(s) => &s.value,
        other => panic!("not a scalar: {other:?}"),
    }
}

#[test]
fn duplicate_keys_compare_resolved_values_with_strict_equality() {
    // 1, 0x1 and 1.0 are all the number 1
    assert_eq!(duplicate_errors("1: a\n0x1: b\n1.0: c\n"), 2);
    // the string "1" is not the number 1
    assert_eq!(duplicate_errors("\"1\": a\n1: b\n"), 0);
    // NaN !== NaN
    assert_eq!(duplicate_errors(".nan: a\n.nan: b\n"), 0);
    // 0 === -0
    assert_eq!(duplicate_errors("0: a\n-0: b\n"), 1);
    // null keys (empty, ~, null) are the same value
    assert_eq!(duplicate_errors("~: a\nnull: b\n"), 1);
    // same plain string twice
    assert_eq!(duplicate_errors("a: 1\na: 2\n"), 1);
}

#[test]
fn double_quoted_escape_of_a_lone_surrogate_keeps_the_code_unit() {
    let d = doc("\"\\ud800\"\n");
    assert_eq!(d.errors.len(), 0);
    let value = scalar(d.contents.as_ref().unwrap());
    assert_eq!(value, &ScalarValue::LoneSurrogateString(vec![0xd800]));
    // a valid pair written as two escapes joins into one character
    let d = doc("\"\\ud83d\\ude00\"\n");
    assert_eq!(
        scalar(d.contents.as_ref().unwrap()),
        &ScalarValue::String("😀".to_owned())
    );
}

#[test]
fn code_point_above_the_unicode_range_throws_the_v8_range_error() {
    let d = doc("\"\\U00110000\"\n");
    assert_eq!(d.errors.len(), 1, "{:?}", d.errors);
    assert_eq!(d.errors[0].message, "Invalid code point 1114112");
    assert_eq!(d.errors[0].code, ErrorCode::ResourceExhaustion);
}

#[test]
fn long_hex_and_octal_integers_round_like_parse_int() {
    // 17 f digits: 2^68 - 1 rounds to 2^68
    let d = doc("0xfffffffffffffffff\n");
    assert_eq!(
        scalar(d.contents.as_ref().unwrap()),
        &ScalarValue::Number(2f64.powi(68))
    );
    // 0o with 30 sevens: 2^90 - 1 rounds to 2^90
    let d = doc("0o777777777777777777777777777777\n");
    assert_eq!(
        scalar(d.contents.as_ref().unwrap()),
        &ScalarValue::Number(2f64.powi(90))
    );
    // more than 308 decimal digits overflow to Infinity
    let d = doc(&format!("{}\n", "9".repeat(400)));
    assert_eq!(
        scalar(d.contents.as_ref().unwrap()),
        &ScalarValue::Number(f64::INFINITY)
    );
}

#[test]
fn deep_nesting_is_cut_off_instead_of_overflowing_the_stack() {
    // 2 MiB test thread, debug build
    for text in [
        "- ".repeat(100_000),
        "[".repeat(100_000),
        "{a: ".repeat(100_000),
    ] {
        let d = doc(&text);
        assert!(
            d.errors
                .iter()
                .any(|e| e.code == ErrorCode::ResourceExhaustion)
        );
    }
}

#[test]
fn fifty_thousand_flat_keys_parse_linearly() {
    let mut input = String::with_capacity(50_000 * 14);
    for i in 0..50_000 {
        let _ = writeln!(input, "k{i}: {i}");
    }
    let start = Instant::now();
    let d = doc(&input);
    let elapsed = start.elapsed();
    let budget = if cfg!(debug_assertions) {
        Duration::from_secs(3)
    } else {
        Duration::from_secs(1)
    };
    assert!(elapsed < budget, "50k keys took {elapsed:?}");
    assert!(d.errors.is_empty(), "{:?}", d.errors);
    let NodeKind::Map(map) = &d.contents.as_ref().unwrap().kind else {
        panic!("expected map");
    };
    assert_eq!(map.items.len(), 50_000);
}

#[test]
fn large_mapping_duplicate_keys_preserve_js_strict_eq_across_hash_threshold() {
    let mut block = String::new();
    for i in 0..20 {
        let _ = writeln!(block, "u{i}: {i}");
    }
    block.push_str(
        "1: a\n0x1: b\n1.0: c\n\"1\": d\n.nan: e\n.nan: f\n0: g\n-0: h\n~: i\nnull: j\n\
         !!binary R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7: k\n\
         !!binary R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7: l\n\
         !!timestamp 2020-01-01: m\n!!timestamp 2020-01-01: n\n!!merge <<: o\n!!merge <<: p\n",
    );
    // 1==0x1==1.0 (2), 0==-0 (1), ~==null (1) => 4 duplicates; binary/timestamp/merge/nan never collide
    assert_eq!(duplicate_errors(&block), 4);

    let mut flow = String::from("{");
    for i in 0..25 {
        if i > 0 {
            flow.push_str(", ");
        }
        let _ = write!(flow, "k{i}: {i}");
    }
    flow.push_str(", k7: 99, .nan: 1, .nan: 2, 0: a, -0: b}");
    assert_eq!(duplicate_errors(&flow), 2);
}
