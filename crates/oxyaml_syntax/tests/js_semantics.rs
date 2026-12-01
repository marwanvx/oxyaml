//! Cases where eemeli/yaml's behaviour comes from JavaScript itself (verified against the oracle with node).

use oxyaml_syntax::{ErrorCode, Node, NodeKind, ParseOptions, ScalarValue, YamlDocument, parse};

fn doc(text: &str) -> YamlDocument {
    parse(text, &ParseOptions::default()).documents.remove(0)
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
