//! YAML 1.1 resolution and yls's three custom tag forms. Expected values are what yls's own `parse()` gives
//! (checked by tools/syntax-diff `--version 1.1` and `--custom-tags`, including tools/syntax-diff/cases/).
use oxyaml_syntax::{
    CustomReturnType as Ret, CustomTag, CustomTagKind as Kind, Node, NodeKind, ParseOptions,
    ScalarValue as V, Version, parse,
};

fn doc_of(text: &str, options: &ParseOptions) -> oxyaml_syntax::YamlDocument {
    std::sync::Arc::unwrap_or_clone(parse(text, options).documents.remove(0))
}

/// The values of the scalars of a flow sequence document `[a, b, ...]`.
fn seq_values(text: &str, version: Version) -> Vec<V> {
    let options = ParseOptions {
        version,
        ..ParseOptions::default()
    };
    let d = doc_of(text, &options);
    assert!(d.errors.is_empty(), "{:?}", d.errors);
    let Some(Node {
        kind: NodeKind::Seq(s),
        ..
    }) = d.contents
    else {
        panic!("no sequence")
    };
    s.items
        .iter()
        .map(|n| n.as_scalar().expect("scalar").value.clone())
        .collect()
}

#[test]
fn yaml_1_1_resolves_booleans_numbers_and_sexagesimals() {
    let got = seq_values(
        "[yes, No, ON, off, y, N, 010, -010, 0b101, 0x_1f, 1_000, 1:20, -1:20:30, 1:20.5, 1_0.5, 1e3, 0o17, 0_8, 1:60, 2, ~]",
        Version::V1_1,
    );
    let n = V::Number;
    let want = vec![
        V::Bool(true),
        V::Bool(false),
        V::Bool(true),
        V::Bool(false),
        V::Bool(true),
        V::Bool(false),
        n(8.0),
        n(-8.0),
        n(5.0),
        n(31.0),
        n(1000.0),
        n(80.0),
        n(-4830.0),
        n(80.5),
        n(10.5),
        n(1000.0),
        V::String("0o17".into()),
        n(8.0),
        V::String("1:60".into()),
        n(2.0),
        V::Null,
    ];
    assert_eq!(got, want);
}

#[test]
fn yaml_1_2_keeps_the_same_words_as_core_values() {
    let got = seq_values("[yes, 010, 0b101, 1:20, 1_000, 0o17, on]", Version::V1_2);
    let s = |t: &str| V::String(t.into());
    let want = vec![
        s("yes"),
        V::Number(10.0),
        s("0b101"),
        s("1:20"),
        s("1_000"),
        V::Number(15.0),
        s("on"),
    ];
    assert_eq!(got, want);
}

#[test]
fn yaml_1_1_degenerate_digit_strings_are_nan_like_parse_int() {
    let got = seq_values("[0b_, 0x_, 0_, '.', -.]", Version::V1_1);
    // quoted '.' is a string; plain `0b_`, `0x_`, `0_` match the 1.1 regexes and parseInt('') is NaN
    assert!(matches!(got[0], V::Number(x) if x.is_nan()), "{got:?}");
    assert!(matches!(got[1], V::Number(x) if x.is_nan()), "{got:?}");
    assert!(matches!(got[2], V::Number(x) if x.is_nan()), "{got:?}");
    assert_eq!(got[3], V::String(".".into()));
    assert!(matches!(got[4], V::Number(x) if x.is_nan()), "{got:?}");
}

#[test]
fn yaml_1_1_merge_key_and_timestamp() {
    let options = ParseOptions {
        version: Version::V1_1,
        ..ParseOptions::default()
    };
    let d = doc_of("<<: {a: 1}\nt: 2001-12-14\nv: <<", &options);
    let Some(Node {
        kind: NodeKind::Map(m),
        ..
    }) = d.contents
    else {
        panic!()
    };
    assert_eq!(m.items[0].key.as_scalar().unwrap().value, V::MergeKey);
    assert_eq!(
        m.items[1]
            .value
            .as_ref()
            .unwrap()
            .as_scalar()
            .unwrap()
            .value,
        V::Timestamp(1_008_288_000_000.0)
    );
    // a merge key only at a key position
    assert_eq!(
        m.items[2]
            .value
            .as_ref()
            .unwrap()
            .as_scalar()
            .unwrap()
            .value,
        V::String("<<".into())
    );
    // the 1.2 schema leaves them strings
    let d = doc_of("<<: 1\nt: 2001-12-14", &ParseOptions::default());
    let Some(Node {
        kind: NodeKind::Map(m),
        ..
    }) = d.contents
    else {
        panic!()
    };
    assert_eq!(
        m.items[0].key.as_scalar().unwrap().value,
        V::String("<<".into())
    );
    assert_eq!(
        m.items[1]
            .value
            .as_ref()
            .unwrap()
            .as_scalar()
            .unwrap()
            .value,
        V::String("2001-12-14".into())
    );
}

#[test]
fn yaml_directive_switches_the_schema_and_stays_until_the_next_one() {
    // eemeli/yaml: Directives.atDocument copies the version, so a `%YAML 1.1` also governs the later documents
    let file = parse(
        "%YAML 1.1\n---\nyes\n...\n---\nyes\n...\n%YAML 1.2\n---\nyes\n",
        &ParseOptions::default(),
    );
    let v = |i: usize| {
        file.documents[i]
            .contents
            .as_ref()
            .unwrap()
            .as_scalar()
            .unwrap()
            .value
            .clone()
    };
    assert_eq!(
        (v(0), v(1), v(2)),
        (V::Bool(true), V::Bool(true), V::String("yes".into()))
    );
    assert_eq!(file.documents[1].directives.yaml.version, Version::V1_1);
    // the option sets the version of documents before any directive
    let options = ParseOptions {
        version: Version::V1_1,
        ..ParseOptions::default()
    };
    let file = parse("yes\n...\n%YAML 1.2\n---\nyes\n", &options);
    let v = |i: usize| {
        file.documents[i]
            .contents
            .as_ref()
            .unwrap()
            .as_scalar()
            .unwrap()
            .value
            .clone()
    };
    assert_eq!((v(0), v(1)), (V::Bool(true), V::String("yes".into())));
}

#[test]
fn custom_tag_forms() {
    let t = |s: &str| CustomTag::parse(s).map(|c| (c.tag, c.kind, c.return_type));
    let tag = |s: &str, k, r| Some((s.to_owned(), k, r));
    assert_eq!(t("!Tag"), tag("!Tag", Kind::Scalar, None));
    assert_eq!(t("!Tag mapping"), tag("!Tag", Kind::Mapping, None));
    assert_eq!(t("!Tag sequence"), tag("!Tag", Kind::Sequence, None));
    assert_eq!(
        t("!Tag scalar:number"),
        tag("!Tag", Kind::Scalar, Some(Ret::Number))
    );
    // trimmed, any whitespace, case-insensitive, aliases, extra words ignored
    assert_eq!(
        t("  !Tag\u{a0}\tMAPPING:Object  more words "),
        tag("!Tag", Kind::Mapping, Some(Ret::Object))
    );
    assert_eq!(
        t("!T sequence:sequence"),
        tag("!T", Kind::Sequence, Some(Ret::Array))
    );
    assert_eq!(
        t("!T mapping:scalar"),
        tag("!T", Kind::Mapping, Some(Ret::String))
    );
    assert_eq!(
        t("!T scalar:integer"),
        tag("!T", Kind::Scalar, Some(Ret::Integer))
    );
    assert_eq!(
        t("!T scalar:boolean"),
        tag("!T", Kind::Scalar, Some(Ret::Boolean))
    );
    assert_eq!(
        t("!T scalar:null"),
        tag("!T", Kind::Scalar, Some(Ret::Null))
    );
    // yls quirks: the check for a third part is a truthiness test, and the alias table is a plain object
    assert_eq!(
        t("!T scalar:string:"),
        tag("!T", Kind::Scalar, Some(Ret::String))
    );
    assert_eq!(t("!T scalar:constructor"), tag("!T", Kind::Scalar, None));
}

#[test]
fn invalid_custom_tags_are_ignored() {
    for bad in [
        "",
        "   ",
        "!T foo",
        "!T scalar:bogus",
        "!T scalar:",
        "!T scalar:string:x",
        "!T :string",
        "!T mapping:object:array",
    ] {
        assert_eq!(CustomTag::parse(bad), None, "{bad:?}");
    }
    let all = CustomTag::from_settings(&["!A", "nope nope", "!B mapping"]);
    assert_eq!(
        all.iter().map(|c| c.tag.as_str()).collect::<Vec<_>>(),
        ["!A", "!B"]
    );
}

fn with_tags(tags: &[&str]) -> ParseOptions {
    ParseOptions::from_settings(Version::V1_2, tags)
}

fn messages(d: &oxyaml_syntax::YamlDocument) -> Vec<String> {
    d.errors
        .iter()
        .chain(&d.warnings)
        .map(|e| e.message.clone())
        .collect()
}

#[test]
fn custom_tags_resolve_by_kind_and_keep_the_return_type() {
    let options = with_tags(&[
        "!Ref",
        "!Sub scalar:string",
        "!Map mapping:object",
        "!List sequence:array",
        "!Num scalar:number",
    ]);
    let d = doc_of(
        "a: !Ref x\nb: !Sub y\nc: !Map {k: v}\nd: !List [1]\ne: !Num 12\nf: !Map\n  k: v\n",
        &options,
    );
    assert!(messages(&d).is_empty(), "{:?}", messages(&d));
    let Some(Node {
        kind: NodeKind::Map(m),
        ..
    }) = d.contents
    else {
        panic!()
    };
    let got: Vec<_> = m
        .items
        .iter()
        .map(|p| {
            let v = p.value.as_ref().unwrap();
            (v.tag.clone().unwrap(), v.custom_tag_return_type)
        })
        .collect();
    let want: Vec<_> = [
        ("!Ref", None),
        ("!Sub", Some(Ret::String)),
        ("!Map", Some(Ret::Object)),
        ("!List", Some(Ret::Array)),
        ("!Num", Some(Ret::Number)),
        ("!Map", Some(Ret::Object)),
    ]
    .into_iter()
    .map(|(t, r)| (t.to_owned(), r))
    .collect();
    assert_eq!(got, want);
    // a scalar tag keeps the scalar's string value (no number conversion: the type is metadata for the schema validator)
    assert_eq!(
        m.items[4]
            .value
            .as_ref()
            .unwrap()
            .as_scalar()
            .unwrap()
            .value,
        V::String("12".into())
    );
}

#[test]
fn custom_tag_on_the_wrong_kind_is_unresolved() {
    let options = with_tags(&["!Scalar", "!Map mapping", "!Seq sequence"]);
    let d = doc_of(
        "a: !Scalar {k: v}\nb: !Map text\nc: !Seq {k: v}\nd: !Unknown x\n",
        &options,
    );
    assert_eq!(
        messages(&d),
        [
            "Unresolved tag: !Scalar",
            "Unresolved tag: !Map",
            "Unresolved tag: !Seq",
            "Unresolved tag: !Unknown"
        ]
    );
    // the tags are unknown without the setting
    let d = doc_of("a: !Scalar x", &ParseOptions::default());
    assert_eq!(messages(&d), ["Unresolved tag: !Scalar"]);
}

#[test]
fn include_tag_is_always_present_and_needs_a_value() {
    let d = doc_of(
        "a: !include file.yaml\nb: !include\nc: !include   \n",
        &ParseOptions::default(),
    );
    assert_eq!(
        messages(&d),
        ["!include without value", "!include without value"]
    );
    let Some(Node {
        kind: NodeKind::Map(m),
        ..
    }) = d.contents
    else {
        panic!()
    };
    assert_eq!(
        m.items[0]
            .value
            .as_ref()
            .unwrap()
            .as_scalar()
            .unwrap()
            .value,
        V::String("file.yaml".into())
    );
    assert_eq!(
        m.items[1]
            .value
            .as_ref()
            .unwrap()
            .as_scalar()
            .unwrap()
            .value,
        V::Undefined
    );
}
