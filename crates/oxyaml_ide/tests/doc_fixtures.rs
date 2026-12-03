use std::collections::HashMap;
use std::fs;
use std::path::Path;

use oxyaml_ide::formatting::doc::{
    Align, BREAK_PARENT, Doc, EndOfLine, GroupId, GroupOptions, HARDLINE_WITHOUT_BREAK_PARENT,
    LINE, LINE_SUFFIX_BOUNDARY, LITERALLINE_WITHOUT_BREAK_PARENT, PrintError, PrintOptions,
    SOFTLINE, TRIM, align, conditional_group, dedent, dedent_to_root, fill, group, hardline,
    if_break, indent, indent_if_break, label, line_suffix, literalline, mark_as_root,
    print_doc_to_string, replace_end_of_line,
};
use oxyaml_syntax::MAX_DEPTH;
use serde_json::Value;

#[derive(Default)]
struct FixtureDoc {
    ids: HashMap<String, GroupId>,
}

impl FixtureDoc {
    fn group_id(&mut self, value: &Value) -> Option<GroupId> {
        let name = value.as_str()?;
        let next = u32::try_from(self.ids.len()).expect("fixture group count");
        Some(*self.ids.entry(name.to_owned()).or_insert(GroupId(next)))
    }

    fn parts(&mut self, value: &Value) -> Vec<Doc> {
        value
            .as_array()
            .expect("doc parts")
            .iter()
            .map(|part| self.doc(part))
            .collect()
    }

    fn doc(&mut self, value: &Value) -> Doc {
        if let Some(text) = value.as_str() {
            return Doc::from(text);
        }
        if let Some(parts) = value.as_array() {
            if let [line, parent] = parts.as_slice()
                && parent["type"] == "break-parent"
                && line["type"] == "line"
                && line["hard"] == true
            {
                return if line["literal"] == true {
                    literalline()
                } else {
                    hardline()
                };
            }
            return Doc::array(self.parts(value));
        }
        let contents = &value["contents"];
        match value["type"].as_str().expect("doc type") {
            "group" => {
                let id = self.group_id(&value["id"]);
                let should_break = value["break"] == true;
                if value["expandedStates"].is_array() && contents == &value["expandedStates"][0] {
                    conditional_group(
                        self.parts(&value["expandedStates"]),
                        GroupOptions {
                            id,
                            should_break,
                            expanded_states: None,
                        },
                    )
                    .expect("conditional group")
                } else {
                    group(
                        self.doc(contents),
                        GroupOptions {
                            id,
                            should_break,
                            expanded_states: value["expandedStates"]
                                .is_array()
                                .then(|| self.parts(&value["expandedStates"])),
                        },
                    )
                }
            }
            "align" => {
                let contents = self.doc(contents);
                match &value["n"] {
                    Value::Number(n) if n.as_i64() == Some(-1) => dedent(contents),
                    Value::Number(n) => {
                        align(Align::Width(n.as_f64().expect("align width")), contents)
                    }
                    Value::String(s) => align(Align::Text(s.clone()), contents),
                    n if n["type"] == "root" => mark_as_root(contents),
                    n if n["$number"] == "-Infinity" => dedent_to_root(contents),
                    n => panic!("invalid align: {n}"),
                }
            }
            "fill" => fill(self.parts(&value["parts"])),
            "indent" => indent(self.doc(contents)),
            "if-break" => if_break(
                self.doc(&value["breakContents"]),
                self.doc(&value["flatContents"]),
                self.group_id(&value["groupId"]),
            ),
            "indent-if-break" => indent_if_break(
                self.doc(contents),
                self.group_id(&value["groupId"]),
                value["negate"] == true,
            ),
            "label" => label(value["label"].clone(), self.doc(contents)),
            "line" if value["literal"] == true => LITERALLINE_WITHOUT_BREAK_PARENT,
            "line" if value["hard"] == true => HARDLINE_WITHOUT_BREAK_PARENT,
            "line" if value["soft"] == true => SOFTLINE,
            "line" => LINE,
            "line-suffix" => line_suffix(self.doc(contents)),
            "line-suffix-boundary" => LINE_SUFFIX_BOUNDARY,
            "break-parent" => BREAK_PARENT,
            "trim" => TRIM,
            other => panic!("unexpected fixture doc type: {other}"),
        }
    }
}

fn check_doc_fixtures(dir: &Path) {
    let fixtures: Vec<_> = fs::read_dir(dir)
        .expect("doc fixture directory")
        .map(|entry| entry.expect("doc fixture directory entry").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect();
    assert!(!fixtures.is_empty(), "doc fixture directory is empty");
    for path in fixtures {
        let fixture: Value = serde_json::from_slice(&fs::read(&path).expect("doc fixture file"))
            .expect("fixture JSON");
        let mut doc = FixtureDoc::default().doc(&fixture["doc"]);
        if fixture["replaceEndOfLine"] == true {
            doc = replace_end_of_line(&doc, &literalline()).expect("replace end of line");
        }
        let options = &fixture["options"];
        assert_eq!(options["endOfLine"], "lf");
        let options = PrintOptions {
            print_width: if options["printWidth"]["$number"] == "Infinity" {
                f64::INFINITY
            } else {
                options["printWidth"].as_f64().expect("print width")
            },
            tab_width: options["tabWidth"].as_f64().expect("tab width"),
            use_tabs: options["useTabs"].as_bool().expect("use tabs"),
            end_of_line: EndOfLine::Lf,
        };
        let printed = print_doc_to_string(&doc, options)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        assert_eq!(
            printed.as_bytes(),
            fixture["formatted"]
                .as_str()
                .expect("expected output")
                .as_bytes(),
            "{}",
            path.display()
        );
    }
}

#[test]
fn doc_fixtures_match_prettier() {
    check_doc_fixtures(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/doc"));
}

#[test]
#[should_panic(expected = "doc fixture directory is empty")]
fn empty_doc_fixture_directory_fails() {
    check_doc_fixtures(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests"));
}

#[test]
fn rejects_excessive_depth_and_oversized_indentation() {
    let options = PrintOptions {
        print_width: 40.0,
        tab_width: 2.0,
        end_of_line: EndOfLine::Lf,
        use_tabs: false,
    };
    let nested_label = (0..20_000).fold(Value::Null, |value, _| Value::Array(vec![value]));
    let allowed = (1..MAX_DEPTH - 1).fold(label(nested_label, BREAK_PARENT), |doc, _| indent(doc));
    assert_eq!(print_doc_to_string(&allowed, options).as_deref(), Ok(""));
    assert!(replace_end_of_line(&allowed, &literalline()).is_ok());

    let too_deep = (0..20_000).fold(allowed, |doc, _| indent(doc));
    assert_eq!(
        print_doc_to_string(&too_deep, options),
        Err(PrintError::DepthLimit)
    );
    assert!(matches!(
        replace_end_of_line(&too_deep, &literalline()),
        Err(PrintError::DepthLimit)
    ));

    let too_wide = align(Align::Width(f64::MAX), LINE);
    assert_eq!(
        print_doc_to_string(&too_wide, options),
        Err(PrintError::OutputTooLarge)
    );
    assert!(matches!(
        conditional_group(Vec::new(), GroupOptions::default()),
        Err(PrintError::EmptyExpandedStates)
    ));
}

#[test]
fn propagated_break_is_shared_across_group_references() {
    // Prettier traverses only the expanded states of the first group. The shared
    // group is marked broken when the second parent is visited.
    let shared = group(
        Doc::array(vec![
            Doc::from("inner"),
            LINE,
            Doc::from("contents"),
            BREAK_PARENT,
        ]),
        GroupOptions::default(),
    );
    let doc = Doc::array(vec![
        group(
            Doc::array(vec![Doc::from("head"), LINE, shared.clone()]),
            GroupOptions {
                expanded_states: Some(vec![Doc::from("packed")]),
                ..GroupOptions::default()
            },
        ),
        hardline(),
        group(
            Doc::array(vec![Doc::from("outer"), LINE, shared]),
            GroupOptions::default(),
        ),
    ]);
    let options = PrintOptions {
        print_width: 40.0,
        tab_width: 2.0,
        end_of_line: EndOfLine::Lf,
        use_tabs: false,
    };
    assert_eq!(
        print_doc_to_string(&doc, options).as_deref(),
        Ok("head inner\ncontents\nouter\ninner\ncontents"),
    );
}
