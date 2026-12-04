use super::convert::collect_flow_map_range;
use super::*;
use crate::{NodeKind, ParseOptions, parse_with};

fn ast_of(text: &str, open_document: bool) -> Ast {
    let mut file = parse_with(
        text,
        &ParseOptions::default(),
        open_document.then_some(text),
    );
    std::sync::Arc::unwrap_or_clone(file.documents.remove(0)).ast
}

fn root_of(ast: &Ast) -> &AstNode {
    ast.node(ast.root().expect("root"))
}

/// The node at the JSON Pointer `p` built from the segments.
fn at<'a>(ast: &'a Ast, segs: &[PathSegment]) -> &'a AstNode {
    ast.node(
        ast.node_at(&KeyPath::from_segments(segs.to_vec()))
            .expect("path resolves"),
    )
}

fn key(k: &str) -> PathSegment {
    PathSegment::Key(k.to_owned())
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
fn key_path_renders_as_json_pointer_and_resolves_back() {
    let ast = ast_of("a:\n  b/c: [x, {~k: 1}]\n", true);
    let one = ast
        .ids()
        .find(|&i| matches!(ast.node(i).kind, AstKind::Number { .. }))
        .expect("the number");
    let path = ast.key_path(one);
    assert_eq!(path.to_string(), "/a/b~1c/1/~0k");
    assert_eq!(
        path.segments(),
        [key("a"), key("b/c"), PathSegment::Index(1), key("~k")]
    );
    assert_eq!(ast.node_at(&path), Some(one));
    assert_eq!(ast.key_path(ast.root().unwrap()).to_string(), "");
    // a key "0" and the index 0 render alike but are different paths
    assert_ne!(KeyPath::root().key("0"), KeyPath::root().index(0));
    assert_eq!(
        KeyPath::root().key("0").to_string(),
        KeyPath::root().index(0).to_string()
    );
    assert!(path.starts_with(&path.parent().unwrap().parent().unwrap()));
}

#[test]
fn key_path_of_a_property_its_key_and_its_value_is_the_same() {
    let ast = ast_of("a:\n  b: 1\n", true);
    let a = at(&ast, &[key("a")]);
    let AstKind::Property { key: k, value } = &a.kind else {
        // node_at gives the value; the property is its parent
        let prop = ast.node(a.parent.unwrap());
        let AstKind::Property { key: k, value } = &prop.kind else {
            panic!("property expected")
        };
        let want = ast.key_path(value.unwrap());
        assert_eq!(ast.key_path(k.unwrap()), want);
        assert_eq!(ast.key_path(a.parent.unwrap()), want);
        assert_eq!(want.to_string(), "/a");
        return;
    };
    panic!("node_at returned the property {k:?} {value:?}");
}

#[test]
fn key_path_of_numeric_boolean_and_null_keys_is_their_js_string() {
    let ast = ast_of("1.5: a\ntrue: b\n~: c\n", true);
    for (seg, want) in [("1.5", "a"), ("true", "b"), ("null", "c")] {
        let AstKind::String(s) = &at(&ast, &[key(seg)]).kind else {
            panic!("string value for {seg}")
        };
        assert_eq!(s.to_lossy(), want);
    }
}

#[test]
fn alias_key_is_a_string_of_the_anchor_name_whose_parent_is_the_object() {
    let ast = ast_of("&k a: 1\n*k : 2\n", true);
    let root = ast.root().unwrap();
    let AstKind::Object { properties } = &ast.node(root).kind else {
        panic!("object")
    };
    let AstKind::Property { key: Some(k), .. } = &ast.node(properties[1]).kind else {
        panic!("second property")
    };
    let key_node = ast.node(*k);
    assert_eq!(key_node.parent, Some(root), "not the property");
    assert!(matches!(&key_node.kind, AstKind::String(s) if s.to_lossy() == "k"));
    // the path of such a key is its object's
    assert!(ast.key_path(*k).is_root());
}

#[test]
fn merge_key_is_the_string_less_than_less_than_and_its_alias_value_is_expanded() {
    let text = "x: &b {x: 1}\nd:\n  <<: *b\n  y: 2\n";
    let ast = ast_of(text, true);
    assert_eq!(ast.len(), 19, "same node count as yls");
    let d = at(&ast, &[key("d")]);
    let AstKind::Object { properties } = &d.kind else {
        panic!("object")
    };
    let AstKind::Property {
        key: Some(k),
        value: Some(v),
    } = &ast.node(properties[0]).kind
    else {
        panic!("merge property")
    };
    assert!(matches!(&ast.node(*k).kind, AstKind::String(s) if s.to_lossy() == "<<"));
    // the value is a copy of the anchored map, in the anchor's place in the text
    let copy = ast.node(*v);
    assert!(matches!(copy.kind, AstKind::Object { .. }));
    assert_eq!(
        &text[copy.range().start().into()..copy.range().end().into()],
        "{x: 1}"
    );
    assert_eq!(copy.parent, Some(properties[0]));
}

#[test]
fn unresolved_alias_is_a_string_of_its_name() {
    let ast = ast_of("a: *nope\n", true);
    assert!(matches!(&at(&ast, &[key("a")]).kind, AstKind::String(s) if s.to_lossy() == "nope"));
}

#[test]
fn alias_cycle_stops_after_max_ref_count_aliases_like_yls() {
    big_stack(|| {
        // node counts of yls's convertAST for the same documents
        assert_eq!(ast_of("&a [*a]\n", true).len(), 1001);
        assert_eq!(ast_of("&a {k: *a}\n", true).len(), 3003);
        assert_eq!(ast_of("&a\n- *a\n- [*a, 1]", true).len(), 3006);
    });
}

#[test]
fn aliased_content_loses_its_custom_tag_return_type_like_yls() {
    let options = ParseOptions::from_settings(crate::Version::V1_2, &["!T scalar:string"]);
    let text = "a: !T &x v\nb: *x\n";
    let doc = parse_with(text, &options, Some(text)).documents.remove(0);
    let ast = &doc.ast;
    let rt = |k: &str| {
        ast.node(ast.node_at(&KeyPath::root().key(k)).unwrap())
            .custom_tag_return_type
    };
    assert!(rt("a").is_some());
    assert_eq!(rt("b"), None);
    // the back reference of the copy is the anchored scalar
    let b = ast.node_at(&KeyPath::root().key("b")).unwrap();
    let Some(Source::Node(n)) = doc.source(ast.node(b).source) else {
        panic!("node source")
    };
    assert_eq!(n.anchor.as_ref().map(|a| a.name.as_str()), Some("x"));
}

#[test]
fn collect_flow_map_range_of_a_map_without_range() {
    let file = crate::parse("{a: 1, b: [2, 3]}", &ParseOptions::default());
    let contents = file.documents[0].contents.as_ref().unwrap();
    let NodeKind::Map(m) = &contents.kind else {
        panic!("map")
    };
    // start of the first key, node end of the last value
    assert_eq!(collect_flow_map_range(&m.items), (1, 16));
    // upstream: [MAX_SAFE_INTEGER, 0] for a map without pairs
    assert_eq!(collect_flow_map_range(&[]), (usize::MAX, 0));
}

#[test]
fn multi_line_ranges_drop_the_line_break_only_while_the_parser_counts_lines() {
    let text = "a: 1\nb: 2\nc: 3\n";
    // the open document ends in an empty line: no line counter, the whole range (yls)
    assert_eq!(u32::from(root_of(&ast_of(text, true)).length), 15);
    // without an open document the counter is on and the range loses the final line break
    assert_eq!(u32::from(root_of(&ast_of(text, false)).length), 14);
    // no trailing line break: the last line is not empty, the counter is on, nothing to drop
    assert_eq!(
        u32::from(root_of(&ast_of("a: 1\nb: 2\nc: 3", true)).length),
        14
    );
    // a blank last line (spaces) counts as empty
    assert!(is_last_line_empty("a: 1\n  "));
    assert!(!is_last_line_empty("a: 1\n  b"));
    assert!(is_last_line_empty("a: 1\r\n\u{a0}"));
    assert!(is_last_line_empty(""));
}

#[test]
fn offsets_are_bytes_and_a_dropped_astral_character_goes_whole() {
    let ast = ast_of("é: 1\nb: 😀\n", false);
    let root = root_of(&ast);
    assert_eq!(u32::from(root.offset), 0);
    // "é: 1\nb: 😀" is 2 + 3 + 1 + 3 + 4 bytes; the line break is dropped
    assert_eq!(u32::from(root.length), 13);
}

#[test]
fn find_node_at_offset_and_visit_follow_upstream() {
    let ast = ast_of("ab: [cd, 1]\n", true);
    let hit = |o: u32, right: bool| {
        ast.node_from_offset(TextSize::new(o), right)
            .map(|id| ast.node(id).type_name())
    };
    assert_eq!(hit(1, false), Some("string")); // inside the key "ab"
    assert_eq!(hit(4, false), Some("array")); // the "[" itself
    assert_eq!(hit(5, true), Some("string")); // "cd"
    assert_eq!(hit(10, false), Some("number")); // the end of the 1 still belongs to it (upstream: offset <= end)
    assert_eq!(hit(11, false), Some("array")); // after the number: the array
    assert_eq!(hit(500, false), None);
    let mut types = Vec::new();
    ast.visit(|_, n| {
        types.push(n.type_name());
        true
    });
    assert_eq!(
        types,
        ["object", "property", "string", "array", "string", "number"]
    );
    // returning false stops the descent into the children of that node
    let mut seen = 0;
    ast.visit(|_, n| {
        seen += 1;
        n.type_name() != "property"
    });
    assert_eq!(seen, 2);
}
