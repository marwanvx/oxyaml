use std::fs;
use std::path::Path;

use oxyaml_ide::formatting::{FormatOptions, ProseWrap, TrailingComma, format};
use serde_json::Value;

fn parse_options(value: &Value) -> FormatOptions {
    let mut options = FormatOptions::default();
    let Some(map) = value.as_object() else {
        return options;
    };
    if let Some(print_width) = map.get("printWidth").and_then(Value::as_u64) {
        options.print_width = usize::try_from(print_width).expect("printWidth");
    }
    if let Some(tab_width) = map.get("tabWidth").and_then(Value::as_u64) {
        options.tab_width = usize::try_from(tab_width).expect("tabWidth");
    }
    if let Some(single_quote) = map.get("singleQuote").and_then(Value::as_bool) {
        options.single_quote = single_quote;
    }
    if let Some(bracket_spacing) = map.get("bracketSpacing").and_then(Value::as_bool) {
        options.bracket_spacing = bracket_spacing;
    }
    if let Some(prose_wrap) = map.get("proseWrap").and_then(Value::as_str) {
        options.prose_wrap = match prose_wrap {
            "always" => ProseWrap::Always,
            "never" => ProseWrap::Never,
            "preserve" => ProseWrap::Preserve,
            other => panic!("unexpected proseWrap: {other}"),
        };
    }
    if let Some(trailing_comma) = map.get("trailingComma").and_then(Value::as_str) {
        options.trailing_comma = match trailing_comma {
            "all" => TrailingComma::All,
            "none" => TrailingComma::None,
            other => panic!("unexpected trailingComma: {other}"),
        };
    }
    options
}

fn check_prettier_yaml_fixtures(dir: &Path) {
    let mut fixtures: Vec<_> = fs::read_dir(dir)
        .expect("prettier YAML fixture directory")
        .map(|entry| entry.expect("fixture directory entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    fixtures.sort();
    assert!(
        !fixtures.is_empty(),
        "prettier YAML fixture directory is empty"
    );

    let mut failures = Vec::new();
    let mut total = 0usize;
    for path in fixtures {
        let cases: Vec<Value> =
            serde_json::from_slice(&fs::read(&path).expect("fixture JSON file"))
                .expect("fixture JSON");
        assert!(!cases.is_empty(), "empty fixture file: {}", path.display());
        for case in cases {
            total += 1;
            let name = case["name"].as_str().expect("case name");
            let input = case["input"].as_str().expect("case input");
            let options = parse_options(&case["options"]);
            let actual = format(input, &options);
            match case["output"].as_str() {
                Some(expected) => match actual {
                    Ok(formatted) if formatted.as_bytes() == expected.as_bytes() => {}
                    Ok(formatted) => failures.push(format!(
                        "{} :: {name}\n--- expected ({} bytes) ---\n{expected:?}\n--- actual ({} bytes) ---\n{formatted:?}",
                        path.file_name().unwrap().to_string_lossy(),
                        expected.len(),
                        formatted.len()
                    )),
                    Err(error) => failures.push(format!(
                        "{} :: {name}\n--- expected Ok, got Err: {error}",
                        path.file_name().unwrap().to_string_lossy()
                    )),
                },
                None => {
                    if let Ok(formatted) = actual {
                        failures.push(format!(
                            "{} :: {name}\n--- expected Err, got Ok:\n{formatted:?}",
                            path.file_name().unwrap().to_string_lossy()
                        ));
                    }
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {total} Prettier YAML fixtures failed:\n{}",
        failures.len(),
        failures
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n\n")
    );
}

#[test]
fn prettier_yaml_fixtures_match() {
    check_prettier_yaml_fixtures(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/prettier-yaml"),
    );
}

#[test]
#[should_panic(expected = "prettier YAML fixture directory is empty")]
fn empty_prettier_yaml_fixture_directory_fails() {
    check_prettier_yaml_fixtures(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests"));
}
