//! Cases from yls `test/yamlCodeActions.test.ts`; the fixture includes the complete upstream actions.
use oxyaml_ide::code_actions::{CodeActionOptions, CodeActionState, get_code_action};
use oxyaml_ide::doc_text::Document;
use oxyaml_syntax::{ColumnUnit, LineIndex, ParseOptions, parse_with};
use serde_json::Value;

#[test]
fn yls_code_actions() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/code_actions/yamlCodeActions.json")).unwrap();
    for case in cases {
        let input = case["input"].as_str().unwrap();
        let uri = "file://~/Desktop/vscode-k8s/test.yaml";
        let index = LineIndex::new(input);
        let document = Document {
            text: input,
            line_index: &index,
            unit: ColumnUnit::Utf16,
        };
        let parsed = parse_with(input, &ParseOptions::default(), Some(input));
        let options = CodeActionOptions {
            indentation: case["indentation"].as_str(),
            line_width: case["lineWidth"].as_u64().unwrap().try_into().unwrap(),
            show_document: case["showDocument"].as_bool().unwrap(),
        };
        let mut expected = case["expected"].clone();
        let mut diagnostics = case["diagnostics"].clone();
        if cfg!(windows) {
            lower_file_uris(&mut diagnostics);
            lower_file_uris(&mut expected);
        }
        let uri = if cfg!(windows) {
            uri.to_lowercase()
        } else {
            uri.to_owned()
        };
        let actual = get_code_action(
            document,
            &parsed,
            &uri,
            &case["range"],
            diagnostics,
            options,
            &CodeActionState::default(),
        );
        assert_eq!(actual, Ok(expected), "{}", case["name"]);
    }
}

fn lower_file_uris(value: &mut Value) {
    match value {
        Value::String(s) if s.starts_with("file://") => s.make_ascii_lowercase(),
        Value::Array(values) => values.iter_mut().for_each(lower_file_uris),
        Value::Object(object) => {
            for (key, mut value) in std::mem::take(object) {
                lower_file_uris(&mut value);
                let key = if key.starts_with("file://") {
                    key.to_ascii_lowercase()
                } else {
                    key
                };
                object.insert(key, value);
            }
        }
        _ => {}
    }
}
