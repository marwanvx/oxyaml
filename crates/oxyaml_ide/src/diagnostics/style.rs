//! Optional style and key-ordering validators: `services/validation/yaml-style.js` and
//! `services/validation/map-key-order.js`.
//!
//! Both walk the composed tree in eemeli/yaml's pre-order (`visit`), mirroring yls's `srcToken` reads and `TypeError`
//! throws (which `doValidation`'s catch swallows, dropping the document and any after it).

use std::cmp::Ordering;
use std::sync::LazyLock;

use icu_collator::{Collator, CollatorBorrowed, CollatorPreferences, options::CollatorOptions};
use oxyaml_settings::FlowStyle;
use oxyaml_syntax::{
    FlowToken, MAX_DEPTH, Node, NodeKind, Pair, ScalarValue, TextSize, YamlDocument,
    number_to_string,
};
use serde_json::{Map as JsonMap, Number as JsonNumber, Value, json};

use super::positions::Positions;
use super::{Diagnostic, DiagnosticCode, Range, SOURCE, Severity, Thrown};
use crate::messages;

/// Diagnostic codes from `yaml-style.js` and `map-key-order.js`.
pub(crate) const CODE_FLOW_MAP: &str = "flowMap";
pub(crate) const CODE_FLOW_SEQ: &str = "flowSeq";
pub(crate) const CODE_MAP_KEY_ORDER: &str = "mapKeyOrder";

/// Root/English ICU collator (tertiary strength) matching Node's default `String.prototype.localeCompare`.
pub(crate) static COLLATOR: LazyLock<CollatorBorrowed<'static>> = LazyLock::new(|| {
    Collator::try_new(CollatorPreferences::default(), CollatorOptions::default())
        .expect("compiled ICU root collation data")
});

/// `yaml.style.flowMapping`, `yaml.style.flowSequence` and `yaml.keyOrdering`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StyleOptions {
    pub flow_mapping: FlowStyle,
    pub flow_sequence: FlowStyle,
    pub key_ordering: bool,
}

impl Default for StyleOptions {
    fn default() -> Self {
        Self {
            flow_mapping: FlowStyle::Allow,
            flow_sequence: FlowStyle::Allow,
            key_ordering: false,
        }
    }
}

impl StyleOptions {
    /// Extracts the style and key-ordering settings from server [`Settings`](oxyaml_settings::Settings).
    #[must_use]
    pub const fn from_settings(settings: &oxyaml_settings::Settings) -> Self {
        Self {
            flow_mapping: settings.style.flow_mapping,
            flow_sequence: settings.style.flow_sequence,
            key_ordering: settings.key_ordering,
        }
    }
}

/// `YAMLStyleValidator.validate(document, yamlDoc)` (`services/validation/yaml-style.js`).
pub(super) fn validate_style(
    document: &YamlDocument,
    style: StyleOptions,
    positions: &Positions<'_>,
) -> Result<Vec<Diagnostic>, Thrown> {
    let forbid_mapping = style.flow_mapping == FlowStyle::Forbid;
    let forbid_sequence = style.flow_sequence == FlowStyle::Forbid;
    if !forbid_mapping && !forbid_sequence {
        return Ok(Vec::new());
    }
    let mut result = Vec::new();
    let mut work: Vec<&Node> = Vec::new();
    if let Some(root) = &document.contents {
        work.push(root);
    }
    while let Some(node) = work.pop() {
        match &node.kind {
            NodeKind::Map(map) => {
                if forbid_mapping {
                    report_flow(
                        map.flow_token(),
                        node.range.start,
                        messages::FLOW_MAPPING_FORBIDDEN,
                        CODE_FLOW_MAP,
                        positions,
                        &mut result,
                    )?;
                }
                push_pairs(&mut work, &map.items);
            }
            NodeKind::Seq(seq) => {
                if forbid_sequence {
                    report_flow(
                        seq.flow_token(),
                        node.range.start,
                        messages::FLOW_SEQUENCE_FORBIDDEN,
                        CODE_FLOW_SEQ,
                        positions,
                        &mut result,
                    )?;
                }
                work.extend(seq.items.iter().rev());
            }
            NodeKind::PairSeq(seq) => {
                // `!!pairs` and `!!omap` inherit from `YAMLSeq` upstream (`isSeq` is true).
                if forbid_sequence {
                    report_flow(
                        seq.flow_token(),
                        node.range.start,
                        messages::FLOW_SEQUENCE_FORBIDDEN,
                        CODE_FLOW_SEQ,
                        positions,
                        &mut result,
                    )?;
                }
                push_pairs(&mut work, &seq.items);
            }
            NodeKind::Scalar(_) | NodeKind::Alias(_) => {}
        }
    }
    Ok(result)
}

fn report_flow(
    token: FlowToken,
    start: TextSize,
    message: &'static str,
    code: &'static str,
    positions: &Positions<'_>,
    out: &mut Vec<Diagnostic>,
) -> Result<(), Thrown> {
    match token {
        FlowToken::None => Ok(()),
        // `node.end[0].offset` throws `TypeError` when the collection has no `end` token.
        FlowToken::Unclosed => Err(Thrown),
        FlowToken::End(end_offset) => {
            // yls adds 1 to the end token's column rather than its offset.
            let mut end = positions.position_at(usize::from(end_offset));
            end.col += 1;
            out.push(Diagnostic {
                range: Range {
                    start: positions.position_at(usize::from(start)),
                    end,
                },
                message: message.to_owned(),
                severity: Severity::Error,
                code: DiagnosticCode::String(code),
                source: SOURCE.into(),
                tags: Vec::new(),
                related: None,
                data: None,
            });
            Ok(())
        }
    }
}

/// `MapKeyOrderValidator.validate(document, yamlDoc)` (`services/validation/map-key-order.js`).
pub(super) fn validate_key_order(
    document: &YamlDocument,
    style: StyleOptions,
    text: &str,
    positions: &Positions<'_>,
) -> Result<Vec<Diagnostic>, Thrown> {
    if !style.key_ordering {
        return Ok(Vec::new());
    }
    let mut result = Vec::new();
    let mut work: Vec<&Node> = Vec::new();
    if let Some(root) = &document.contents {
        work.push(root);
    }
    while let Some(node) = work.pop() {
        match &node.kind {
            NodeKind::Map(map) => {
                if let Some((first, rest)) = map.items.split_first() {
                    let mut prev_node = &first.key;
                    let mut prev_key = key_to_string(prev_node);
                    for pair in rest {
                        let curr_key = key_to_string(&pair.key);
                        if COLLATOR.compare(&prev_key, &curr_key) == Ordering::Greater {
                            let Some(range) = prev_node.source_token_range(text) else {
                                return Err(Thrown);
                            };
                            result.push(Diagnostic {
                                range: Range {
                                    start: positions.position_at(usize::from(range.start())),
                                    end: positions.position_at(usize::from(range.end())),
                                },
                                message: messages::wrong_key_order(&prev_key),
                                severity: Severity::Error,
                                code: DiagnosticCode::String(CODE_MAP_KEY_ORDER),
                                source: SOURCE.into(),
                                tags: Vec::new(),
                                related: None,
                                data: None,
                            });
                            break;
                        }
                        prev_node = &pair.key;
                        prev_key = curr_key;
                    }
                }
                push_pairs(&mut work, &map.items);
            }
            NodeKind::PairSeq(seq) => push_pairs(&mut work, &seq.items),
            NodeKind::Seq(seq) => work.extend(seq.items.iter().rev()),
            NodeKind::Scalar(_) | NodeKind::Alias(_) => {}
        }
    }
    Ok(result)
}

/// Pushes keys and values in reverse so pre-order visits each pair's key before its value.
fn push_pairs<'a>(work: &mut Vec<&'a Node>, pairs: &'a [Pair]) {
    for pair in pairs.iter().rev() {
        if let Some(value) = &pair.value {
            work.push(value);
        }
        work.push(&pair.key);
    }
}

/// JS `String(node)` via eemeli/yaml's `toString()` without a stringify context.
fn key_to_string(node: &Node) -> String {
    match &node.kind {
        NodeKind::Scalar(scalar) => scalar_to_string(&scalar.value),
        NodeKind::Alias(alias) => format!("*{}", alias.source),
        NodeKind::Map(_) | NodeKind::Seq(_) | NodeKind::PairSeq(_) => {
            serde_json::to_string(&node_to_json(node, 0)).unwrap_or_default()
        }
    }
}

fn scalar_to_string(value: &ScalarValue) -> String {
    match value {
        ScalarValue::Null => "null".to_owned(),
        ScalarValue::Undefined => "undefined".to_owned(),
        ScalarValue::Bool(b) => if *b { "true" } else { "false" }.to_owned(),
        ScalarValue::Number(n) => number_to_string(*n),
        ScalarValue::String(s) => s.clone(),
        ScalarValue::LoneSurrogateString(u) => String::from_utf16_lossy(u),
        ScalarValue::Binary(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        ScalarValue::MergeKey => "Symbol(<<)".to_owned(),
        // `Date.prototype.toString()` depends on the host timezone; only `Invalid Date` is locale-free.
        ScalarValue::Timestamp(ms) => {
            if ms.is_nan() {
                "Invalid Date".to_owned()
            } else {
                String::new()
            }
        }
    }
}

/// `JSON.stringify(node)` of a collection key (`toJSON(_, undefined)` in eemeli/yaml).
fn node_to_json(node: &Node, depth: usize) -> Value {
    if depth >= MAX_DEPTH {
        return Value::Null;
    }
    match &node.kind {
        NodeKind::Scalar(scalar) => scalar_to_json(&scalar.value),
        NodeKind::Alias(alias) => json!({ "source": alias.source }),
        NodeKind::Map(map) => {
            let mut obj = JsonMap::with_capacity(map.items.len());
            for pair in &map.items {
                let key = json_object_key(&pair.key, depth + 1);
                let val = pair
                    .value
                    .as_ref()
                    .map_or(Value::Null, |v| node_to_json(v, depth + 1));
                obj.insert(key, val);
            }
            Value::Object(obj)
        }
        NodeKind::Seq(seq) => Value::Array(
            seq.items
                .iter()
                .map(|item| node_to_json(item, depth + 1))
                .collect(),
        ),
        NodeKind::PairSeq(seq) => Value::Array(
            seq.items
                .iter()
                .map(|pair| {
                    let mut obj = JsonMap::with_capacity(1);
                    let key = json_object_key(&pair.key, depth + 1);
                    let val = pair
                        .value
                        .as_ref()
                        .map_or(Value::Null, |v| node_to_json(v, depth + 1));
                    obj.insert(key, val);
                    Value::Object(obj)
                })
                .collect(),
        ),
    }
}

/// `stringifyKey` in eemeli/yaml `addPairToJSMap.js` when `ctx` is undefined: `null` becomes `""`.
fn json_object_key(node: &Node, depth: usize) -> String {
    match &node.kind {
        NodeKind::Scalar(scalar) if matches!(scalar.value, ScalarValue::Null) => String::new(),
        NodeKind::Scalar(scalar) => scalar_to_string(&scalar.value),
        NodeKind::Alias(alias) => {
            serde_json::to_string(&json!({ "source": alias.source })).unwrap_or_default()
        }
        NodeKind::Map(_) | NodeKind::Seq(_) | NodeKind::PairSeq(_) => {
            serde_json::to_string(&node_to_json(node, depth)).unwrap_or_default()
        }
    }
}

fn scalar_to_json(value: &ScalarValue) -> Value {
    match value {
        ScalarValue::Null
        | ScalarValue::Undefined
        | ScalarValue::Timestamp(_)
        | ScalarValue::MergeKey => Value::Null,
        ScalarValue::Bool(b) => Value::Bool(*b),
        ScalarValue::Number(n) => json_number(*n),
        ScalarValue::String(s) => Value::String(s.clone()),
        ScalarValue::LoneSurrogateString(u) => Value::String(String::from_utf16_lossy(u)),
        ScalarValue::Binary(bytes) => json!({ "type": "Buffer", "data": bytes }),
    }
}

/// Matches JS `JSON.stringify` of a number: whole safe integers print without `.0`, non-finite becomes `null`.
#[allow(
    clippy::cast_possible_truncation,
    clippy::float_cmp,
    reason = "bounds and fract() == 0.0 checked before casting"
)]
fn json_number(n: f64) -> Value {
    if !n.is_finite() {
        return Value::Null;
    }
    if n == 0.0 {
        return Value::Number(JsonNumber::from(0));
    }
    if n.fract() == 0.0 && (-9_007_199_254_740_992.0..=9_007_199_254_740_992.0).contains(&n) {
        return Value::Number(JsonNumber::from(n as i64));
    }
    JsonNumber::from_f64(n).map_or(Value::Null, Value::Number)
}

#[cfg(test)]
mod tests {
    use oxyaml_syntax::{ColumnUnit, LineIndex, ParseOptions, Version, parse_with};

    use super::super::{Document, FileSchemas, diagnostics};
    use super::*;

    fn run(text: &str, style: StyleOptions) -> Vec<String> {
        run_with(text, &ParseOptions::default(), style)
    }

    fn run_with(text: &str, options: &ParseOptions, style: StyleOptions) -> Vec<String> {
        let index = LineIndex::new(text);
        let file = parse_with(text, options, Some(text));
        diagnostics(
            Document {
                text,
                line_index: &index,
                unit: ColumnUnit::Utf16,
            },
            options,
            &file,
            &FileSchemas::default(),
            style,
        )
        .into_iter()
        .map(|d| {
            format!(
                "{}:{}-{}:{} {:?} [{}] {}",
                d.range.start.line,
                d.range.start.col,
                d.range.end.line,
                d.range.end.col,
                d.severity,
                d.code,
                d.message
            )
        })
        .collect()
    }

    fn forbid_map() -> StyleOptions {
        StyleOptions {
            flow_mapping: FlowStyle::Forbid,
            ..StyleOptions::default()
        }
    }

    fn forbid_seq() -> StyleOptions {
        StyleOptions {
            flow_sequence: FlowStyle::Forbid,
            ..StyleOptions::default()
        }
    }

    fn forbid_both() -> StyleOptions {
        StyleOptions {
            flow_mapping: FlowStyle::Forbid,
            flow_sequence: FlowStyle::Forbid,
            key_ordering: false,
        }
    }

    fn key_order() -> StyleOptions {
        StyleOptions {
            key_ordering: true,
            ..StyleOptions::default()
        }
    }

    #[test]
    fn allow_reports_no_flow_diagnostics() {
        assert_eq!(
            run("a: {x: 1}\nb: [1, 2]\n", StyleOptions::default()),
            Vec::<String>::new()
        );
    }

    #[test]
    fn forbidden_flow_mapping_and_sequence() {
        assert_eq!(
            run("a: {x: 1}\n", forbid_map()),
            ["0:3-0:9 Error [flowMap] Flow style mapping is forbidden"]
        );
        assert_eq!(
            run("a: [1, 2]\n", forbid_seq()),
            ["0:3-0:9 Error [flowSeq] Flow style sequence is forbidden"]
        );
    }

    #[test]
    fn nested_flow_inside_block_reports_outer_then_inner() {
        assert_eq!(
            run("a:\n  b: {c: [1, 2]}\n", forbid_both()),
            [
                "1:5-1:16 Error [flowMap] Flow style mapping is forbidden",
                "1:9-1:15 Error [flowSeq] Flow style sequence is forbidden",
            ]
        );
    }

    #[test]
    fn unclosed_flow_collection_throws_and_drops_document_while_wrong_closer_reports_both() {
        // yls's `node.end[0].offset` throws when `end` is empty, swallowing the document's diagnostics.
        assert_eq!(run("a: [1, 2", forbid_seq()), Vec::<String>::new());
        assert_eq!(run("a: [1, 2\n", forbid_seq()), Vec::<String>::new());
        assert_eq!(run("a: {x: 1", forbid_map()), Vec::<String>::new());
        // With a wrong closer, `end[0]` is `}` so both the composer error and `flowSeq` are published.
        assert_eq!(
            run("a: [1, 2   }\n", forbid_seq()),
            [
                "0:11-0:13 Error [0] Flow sequence in block collection must be sufficiently indented and end with a ]",
                "0:3-0:12 Error [flowSeq] Flow style sequence is forbidden",
            ]
        );
    }

    #[test]
    fn implicit_map_in_flow_sequence_is_not_a_flow_map_token() {
        assert_eq!(run("[a: 1]\n", forbid_map()), Vec::<String>::new());
        assert_eq!(
            run("[a: 1]\n", forbid_both()),
            ["0:0-0:6 Error [flowSeq] Flow style sequence is forbidden"]
        );
    }

    #[test]
    fn flow_collections_with_yaml11_tags_and_whitespace_wrapper() {
        assert_eq!(
            run(
                "s: !!set {a, b}\np: !!pairs [a: 1]\no: !!omap [a: 1]\n",
                forbid_both()
            ),
            [
                "0:9-0:15 Error [flowMap] Flow style mapping is forbidden",
                "1:11-1:17 Error [flowSeq] Flow style sequence is forbidden",
                "2:10-2:16 Error [flowSeq] Flow style sequence is forbidden",
            ]
        );
        // Whitespace-only input is wrapped in `{...}`, producing an empty flow map.
        assert_eq!(
            run("", forbid_both()),
            ["0:0-0:1 Error [flowMap] Flow style mapping is forbidden"]
        );
        assert_eq!(
            run("  \n", forbid_both()),
            ["0:0-1:1 Error [flowMap] Flow style mapping is forbidden"]
        );
    }

    #[test]
    fn key_ordering_sorted_and_only_first_violation_per_mapping() {
        assert_eq!(run("a: 1\nb: 2\nc: 3\n", key_order()), Vec::<String>::new());
        assert_eq!(
            run("a: 1\nc: 2\nb: 3\n", key_order()),
            ["1:0-1:1 Error [mapKeyOrder] Wrong ordering of key \"c\" in mapping"]
        );
        assert_eq!(
            run("c: 1\nb: 2\na: 3\n", key_order()),
            ["0:0-0:1 Error [mapKeyOrder] Wrong ordering of key \"c\" in mapping"]
        );
    }

    #[test]
    fn key_ordering_uses_icu_collation_for_case_numbers_accents_and_punctuation() {
        // Case: lowercase sorts before uppercase ('a' < 'A' < 'b' < 'B' < 'c').
        assert_eq!(run("a: 1\nB: 2\nc: 3\n", key_order()), Vec::<String>::new());
        assert_eq!(run("a: 1\nA: 2\n", key_order()), Vec::<String>::new());
        assert_eq!(
            run("A: 1\na: 2\n", key_order()),
            ["0:0-0:1 Error [mapKeyOrder] Wrong ordering of key \"A\" in mapping"]
        );
        // Numbers compare as strings ("10" < "9", numeric collation is off).
        assert_eq!(run("10: 1\n9: 2\n", key_order()), Vec::<String>::new());
        assert_eq!(
            run("9: 1\n10: 2\n", key_order()),
            ["0:0-0:1 Error [mapKeyOrder] Wrong ordering of key \"9\" in mapping"]
        );
        // Punctuation < digits < letters, and accents sort with their base letter.
        assert_eq!(
            run("_x: 1\n1: 2\na: 3\n", key_order()),
            Vec::<String>::new()
        );
        assert_eq!(run("e: 1\né: 2\nz: 3\n", key_order()), Vec::<String>::new());
    }

    #[test]
    fn key_ordering_quoted_and_multiline_keys_keep_raw_source_range() {
        assert_eq!(
            run("\"b\": 1\na: 2\n", key_order()),
            ["0:0-0:3 Error [mapKeyOrder] Wrong ordering of key \"b\" in mapping"]
        );
        assert_eq!(
            run("'b x': 1\na: 2\n", key_order()),
            ["0:0-0:5 Error [mapKeyOrder] Wrong ordering of key \"b x\" in mapping"]
        );
        assert_eq!(
            run("? |\n  b\n: 1\na: 2\n", key_order()),
            ["0:2-1:2 Error [mapKeyOrder] Wrong ordering of key \"b\n\" in mapping"]
        );
    }

    #[test]
    fn key_ordering_nested_mappings_multidoc_and_no_trailing_newline() {
        assert_eq!(
            run("z:\n  b: 1\n  a: 2\ny:\n  d: 1\n  c: 2\n", key_order()),
            [
                "0:0-0:1 Error [mapKeyOrder] Wrong ordering of key \"z\" in mapping",
                "1:2-1:3 Error [mapKeyOrder] Wrong ordering of key \"b\" in mapping",
                "4:2-4:3 Error [mapKeyOrder] Wrong ordering of key \"d\" in mapping",
            ]
        );
        assert_eq!(
            run(
                "b: 1\na: 2\n---\nc: 1\nb: 2\n---\na: 1\nb: 2\n",
                key_order()
            ),
            [
                "0:0-0:1 Error [mapKeyOrder] Wrong ordering of key \"b\" in mapping",
                "3:0-3:1 Error [mapKeyOrder] Wrong ordering of key \"c\" in mapping",
            ]
        );
        assert_eq!(
            run("b: 1\na: 2", key_order()),
            ["0:0-0:1 Error [mapKeyOrder] Wrong ordering of key \"b\" in mapping"]
        );
    }

    #[test]
    fn key_ordering_special_keys_and_throws() {
        // Empty key (no srcToken): throws when it is the offending `i - 1` key, silent when sorted.
        assert_eq!(run(": 1\na: 2\n", key_order()), Vec::<String>::new());
        assert_eq!(run("a: 1\n: 2\n", key_order()), Vec::<String>::new());
        // Null scalar `~` has a srcToken and stringifies as "null".
        assert_eq!(
            run("~: 1\na: 2\n", key_order()),
            ["0:0-0:1 Error [mapKeyOrder] Wrong ordering of key \"null\" in mapping"]
        );
        // Collection keys: `{` < `a` so sorted; `b` > `{...}` reports `b`; unsorted pair throws.
        assert_eq!(
            run("? {b: 1}\n: x\na: 2\n", key_order()),
            Vec::<String>::new()
        );
        assert_eq!(
            run("b: 2\n? {a: 1}\n: x\n", key_order()),
            ["0:0-0:1 Error [mapKeyOrder] Wrong ordering of key \"b\" in mapping"]
        );
        assert_eq!(
            run("? {b: 1}\n: x\n? {a: 1}\n: y\n", key_order()),
            Vec::<String>::new()
        );
        // Alias keys stringify as `*name`; YAML 1.1 `<<` stringifies as `Symbol(<<)`.
        assert_eq!(
            run("a: &b 1\nb: &a 2\nc:\n  *b : 1\n  *a : 2\n", key_order()),
            ["3:2-3:4 Error [mapKeyOrder] Wrong ordering of key \"*b\" in mapping"]
        );
        let v11 = ParseOptions {
            version: Version::V1_1,
            custom_tags: Vec::new(),
        };
        assert_eq!(
            run_with("<<: &x {a: 1}\nb: 2\n", &v11, key_order()),
            [
                "0:0-0:2 Error [mapKeyOrder] Wrong ordering of key \"Symbol(<<)\" in mapping",
                "0:4-0:6 Information [0] Unused anchor \"&x\"",
            ]
        );
    }

    #[test]
    fn validator_order_multidoc_throw_unicode_and_disable_comments() {
        // Order: style, then keyOrdering, then unused anchors.
        let all = StyleOptions {
            flow_mapping: FlowStyle::Forbid,
            flow_sequence: FlowStyle::Allow,
            key_ordering: true,
        };
        assert_eq!(
            run("&u b: {d: 1, c: 2}\n", all),
            [
                "0:6-0:18 Error [flowMap] Flow style mapping is forbidden",
                "0:7-0:8 Error [mapKeyOrder] Wrong ordering of key \"d\" in mapping",
                "0:0-0:2 Information [0] Unused anchor \"&u\"",
            ]
        );
        // A throw in doc 2 keeps doc 1; a throw in doc 1 drops both.
        assert_eq!(
            run("a: [1]\n---\nb: [2\n", forbid_seq()),
            ["0:3-0:6 Error [flowSeq] Flow style sequence is forbidden"]
        );
        assert_eq!(
            run("a: [1\n---\nb: [2]\n", forbid_seq()),
            Vec::<String>::new()
        );
        // UTF-16 positions around astral emoji.
        assert_eq!(
            run("😀: {a: 😀}\n", forbid_map()),
            ["0:4-0:11 Error [flowMap] Flow style mapping is forbidden"]
        );
        // `# yaml-language-server-disable` suppresses style and keyOrdering diagnostics.
        assert_eq!(
            run("# yaml-language-server-disable\na: {x: 1}\n", forbid_map()),
            Vec::<String>::new()
        );
        assert_eq!(
            run("# yaml-language-server-disable\nb: 1\na: 2\n", key_order()),
            Vec::<String>::new()
        );
    }
}
