//! The glob port against picomatch: `glob_cases.json` is written by `node tools/oracle/glob-cases.mjs`.

use oxyaml_resolver::glob::FilePatternAssociation;
use serde_json::Value;

#[test]
fn matches_picomatch() {
    let cases: Value = serde_json::from_str(include_str!("glob_cases.json")).expect("json");
    let cases = cases.as_array().expect("array");
    assert!(cases.len() > 3000, "{}", cases.len());
    let mut wrong = Vec::new();
    for case in cases {
        let (pattern, uri, expected) = (
            case[0].as_str().expect("pattern"),
            case[1].as_str().expect("uri"),
            case[2].as_bool().expect("bool"),
        );
        if FilePatternAssociation::new(&[pattern.to_owned()]).matches(uri) != expected {
            wrong.push(format!("{pattern} on {uri}: picomatch says {expected}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ, first: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(15)]
    );
}
