use std::fmt::Write as _;

use oxyaml_ide::formatting::ast::{Ast, Node, NodeKind, ParseOptions, parse, parse_with};
use oxyaml_syntax::{ErrorCode, MAX_DEPTH, json_stringify};
use serde_json::Value;

/// Inputs from yaml-unist-parser's `src/transforms/*.test.ts` through the full parser.
#[test]
fn transform_snapshots() {
    let groups: Value = serde_json::from_str(include_str!("fixtures/yaml_ast_cases.json")).unwrap();
    for (name, fixtures) in groups.as_object().unwrap() {
        let output = test_cases(fixtures.as_array().unwrap());
        insta::assert_snapshot!(name.as_str(), output);
    }
}

/// Inputs and parent snapshots from yaml-unist-parser's `attach.test.ts`, without code frames.
#[test]
fn attachment_snapshots() {
    let cases: Vec<String> =
        serde_json::from_str(include_str!("fixtures/yaml_ast_attach_cases.json")).unwrap();
    let mut output = String::new();
    for (index, source) in cases.iter().enumerate() {
        if index != 0 {
            output.push('\n');
        }
        writeln!(output, "case {}", index + 1).unwrap();
        let ast = parse_with(source, ParseOptions::default()).unwrap();
        let json = serde_json::from_str(&ast.to_json()).unwrap();
        test_cr_lf(source, &json);
        let NodeKind::Root { comments } = &ast.get(ast.root).unwrap().kind else {
            panic!("expected root");
        };
        for &id in comments {
            let comment = ast.get(id).unwrap();
            describe_node(comment, &mut output);
            if let Some(parent) = comment.parent.and_then(|id| ast.get(id)) {
                describe_node(parent, &mut output);
                snapshot_attachment(&ast, parent, &mut output);
            } else {
                writeln!(output, "unattached").unwrap();
            }
        }
    }
    insta::assert_snapshot!("attach", output);
}

/// yaml-unist-parser's `getNodeDescription` in `helpers.ts`.
fn describe_node(node: &Node, output: &mut String) {
    let p = node.position;
    writeln!(
        output,
        "{} ({}:{} ~ {}:{})",
        node.kind.as_str(),
        p.start.line,
        p.start.column,
        p.end.line,
        p.end.column
    )
    .unwrap();
}

/// yaml-unist-parser's `stringifyNode` in `helpers.ts` at the attachment suite's depth.
fn snapshot_attachment(ast: &Ast, parent: &Node, output: &mut String) {
    let kind = parent.kind.as_str();
    write!(output, "<{kind}").unwrap();
    match &parent.kind {
        NodeKind::Plain(value) => {
            write!(output, " value={}", json_stringify(&value.to_lossy())).unwrap();
        }
        NodeKind::Directive { name, parameters } => write!(
            output,
            " name={} parameters={}",
            json_stringify(name),
            serde_json::json!(parameters)
        )
        .unwrap(),
        _ => {}
    }
    output.push_str(">\n");
    if let Some(content) = &parent.content {
        for id in [content.tag, content.anchor].into_iter().flatten() {
            let property = ast.get(id).unwrap();
            let value = match &property.kind {
                NodeKind::Tag(value) | NodeKind::Anchor(Some(value)) => json_stringify(value),
                NodeKind::Anchor(None) => "undefined".to_owned(),
                _ => panic!("expected content property"),
            };
            writeln!(output, "  <{} value={value} />", property.kind.as_str()).unwrap();
        }
    }
    for (slot, ids) in [
        ("leadingComment", parent.leading_comments.as_slice()),
        (
            "middleComment",
            parent
                .content
                .as_ref()
                .map_or(&[], |c| c.middle_comments.as_slice()),
        ),
        ("indicatorComment", parent.indicator_comment.as_slice()),
        ("trailingComment", parent.trailing_comment.as_slice()),
        ("endComment", parent.end_comments.as_slice()),
    ] {
        for &id in ids {
            let NodeKind::Comment(value) = &ast.get(id).unwrap().kind else {
                panic!("expected comment");
            };
            writeln!(output, "  <{slot} value={}>", json_stringify(value)).unwrap();
        }
    }
    writeln!(output, "</{kind}>").unwrap();
}

/// yaml-unist-parser's `testCases` in `helpers.ts`.
fn test_cases(fixtures: &[Value]) -> String {
    let mut output = String::new();
    for fixture in fixtures {
        let source = fixture[0].as_str().unwrap();
        let accepted = fixture[1].as_bool().unwrap();
        writeln!(output, "{source:?}").unwrap();
        let result = parse(source);
        assert_eq!(result.is_ok(), accepted, "{source:?}: {result:?}");
        match result {
            Ok(ast) => {
                let json: Value = serde_json::from_str(&ast.to_json()).unwrap();
                test_cr_lf(source, &json);
                snapshot_node(&json, "", 0, &mut output);
            }
            Err(error) => {
                let p = error.position;
                writeln!(
                    output,
                    "  {} {}:{}..{}:{}",
                    error.message, p.start.line, p.start.column, p.end.line, p.end.column
                )
                .unwrap();
            }
        }
    }
    output
}

/// yaml-unist-parser's `testCrLf` in `helpers.ts`.
fn test_cr_lf(lf_source: &str, lf: &Value) {
    if !lf_source.contains('\n') {
        return;
    }
    let crlf_source = lf_source.replace('\n', "\r\n");
    let crlf: Value = serde_json::from_str(&parse(&crlf_source).unwrap().to_json()).unwrap();
    let lf_source: Vec<_> = lf_source.encode_utf16().collect();
    let crlf_source: Vec<_> = crlf_source.encode_utf16().collect();
    test_cr_lf_node(lf, &crlf, &lf_source, &crlf_source);
}

fn test_cr_lf_node(lf: &Value, crlf: &Value, lf_source: &[u16], crlf_source: &[u16]) {
    match (lf, crlf) {
        (Value::Object(lf), Value::Object(crlf)) => {
            assert_eq!(lf.len(), crlf.len());
            for (key, lf_value) in lf {
                let crlf_value = &crlf[key];
                if key == "position" {
                    assert_eq!(
                        original_text(lf_source, lf_value),
                        original_text(crlf_source, crlf_value).replace("\r\n", "\n")
                    );
                } else {
                    test_cr_lf_node(lf_value, crlf_value, lf_source, crlf_source);
                }
            }
        }
        (Value::Array(lf), Value::Array(crlf)) => {
            assert_eq!(lf.len(), crlf.len());
            for (lf, crlf) in lf.iter().zip(crlf) {
                test_cr_lf_node(lf, crlf, lf_source, crlf_source);
            }
        }
        (Value::String(lf), Value::String(crlf)) => assert_eq!(*lf, crlf.replace("\r\n", "\n")),
        _ => assert_eq!(lf, crlf),
    }
}

fn original_text(source: &[u16], position: &Value) -> String {
    let offset = |end: &str| usize::try_from(position[end]["offset"].as_u64().unwrap()).unwrap();
    String::from_utf16_lossy(
        source
            .get(offset("start")..offset("end"))
            .unwrap_or_default(),
    )
}

/// yaml-unist-parser's `snapshotNode` in `helpers.ts`, with the full transform tree and UTF-16 offsets.
fn snapshot_node(node: &Value, property: &str, depth: usize, output: &mut String) {
    let p = &node["position"];
    write!(
        output,
        "{:width$}{property}{} ",
        "",
        node["type"].as_str().unwrap(),
        width = 2 * depth + 2
    )
    .unwrap();
    for (index, point) in [&p["start"], &p["end"]].into_iter().enumerate() {
        if index != 0 {
            output.push_str("..");
        }
        write!(
            output,
            "{}:{}@{}",
            point["line"], point["column"], point["offset"]
        )
        .unwrap();
    }
    for key in [
        "name",
        "parameters",
        "value",
        "chomping",
        "indent",
        "directivesEndMarker",
        "documentEndMarker",
    ] {
        if let Some(value) = node.get(key) {
            write!(output, " {key}={value}").unwrap();
        }
    }
    output.push('\n');
    for (key, prefix) in [
        ("anchor", "anchor "),
        ("tag", "tag "),
        ("leadingComments", "leading "),
        ("middleComments", "middle "),
        ("indicatorComment", "indicator "),
        ("trailingComment", "trailing "),
        ("endComments", "end "),
        ("children", ""),
        ("comments", "extracted "),
    ] {
        match &node[key] {
            Value::Object(_) => snapshot_node(&node[key], prefix, depth + 1, output),
            Value::Array(children) => {
                for child in children {
                    snapshot_node(child, prefix, depth + 1, output);
                }
            }
            _ => {}
        }
    }
}

#[test]
fn offsets_keep_both_utf16_units_and_utf8_bytes() {
    let ast = parse("😀: 'é'\r\nnext: word").unwrap();
    let node = |children: &[usize]| {
        let mut id = ast.root;
        for &index in children {
            id = ast.get(id).unwrap().children[index];
        }
        ast.get(id).unwrap()
    };
    let value = node(&[0, 1, 0, 0, 1, 0]);
    assert!(matches!(value.kind, NodeKind::QuoteSingle(_)));
    let start = value.position.start;
    assert_eq!(
        (start.line, start.column, start.offset, start.byte),
        (1, 5, 4, 6)
    );
    let next = node(&[0, 1, 0, 1]).position.start;
    assert_eq!(
        (next.line, next.column, next.offset, next.byte),
        (2, 1, 9, 12)
    );
}

#[test]
fn formatter_options_keep_duplicate_keys_and_reject_strict_syntax() {
    for source in [
        "a: 1\na: 2",
        r#"{"a":1,'a':2}"#,
        "<<: 1\n<<: 2",
        "x: !include",
    ] {
        assert!(parse(source).is_ok(), "{source}");
    }
    let options = ParseOptions::default();
    assert!(parse_with("<<: 1\n<<: 2", options).is_ok());
    assert_eq!(
        parse_with("a: 1\na: 2", options).unwrap_err().code,
        Some(ErrorCode::DuplicateKey)
    );
    assert_eq!(
        parse("!!binary bad|base64").unwrap_err().code,
        Some(ErrorCode::TagResolveFailed)
    );
    let source = "a: [1, 2]#comment";
    let error = parse(source).unwrap_err();
    assert_eq!(error.code, Some(ErrorCode::MissingChar));
    assert_eq!(error.source_text, source);
}

#[test]
fn depth_limit_applies_to_the_transform_and_composer() {
    let input = |depth| format!("{}x{}", "[".repeat(depth), "]".repeat(depth));
    assert!(parse(&input(MAX_DEPTH)).is_ok());
    let error = parse(&input(MAX_DEPTH + 1)).unwrap_err();
    assert_eq!(error.code, Some(ErrorCode::ResourceExhaustion));
}

#[test]
fn resolved_pair_items_follow_their_source_tokens() {
    let source = "!!pairs [ &a {foo: bar} ]";
    let json: Value = serde_json::from_str(&parse(source).unwrap().to_json()).unwrap();
    let collection = &json["children"][0]["children"][1]["children"][0];
    let key = &collection["children"][0]["children"][0]["children"][0];
    assert_eq!(key["value"], "foo");
    assert_eq!(key["anchor"]["type"], "anchor");
    assert!(key["anchor"].get("value").is_none());
    assert!(parse("!!pairs [{ }]").is_err());
}
