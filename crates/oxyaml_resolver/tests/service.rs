//! Association from `yaml.schemas` to schema files, and the cache of resolved schemas.

use std::sync::Arc;

use oxyaml_resolver::{Associations, Loader, SchemaService, Source, Workspace};
use oxyaml_settings::{SchemaAssociation, Settings};

fn schema_file(dir: &std::path::Path, name: &str, body: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, body).expect("schema file");
    let uri = url::Url::from_file_path(&path)
        .expect("absolute local path")
        .to_string();
    // yls lowercases a Windows drive letter (`file:///c:/...`)
    match uri.strip_prefix("file:///") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => {
            format!("file:///{}{}", rest[..1].to_ascii_lowercase(), &rest[1..])
        }
        _ => uri,
    }
}

#[test]
fn files_resolve_once_and_several_matches_combine() {
    let dir = std::env::temp_dir().join(format!("oxyaml-resolver-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let one = schema_file(&dir, "one.json", r#"{"type": "object", "required": ["a"]}"#);
    let two = schema_file(
        &dir,
        "two.json",
        r#"{"properties": {"b": {"type": "number"}}}"#,
    );
    let missing = format!("{one}.missing");
    let mut settings = Settings::default();
    let entry = |uri: &str, globs: &[&str]| SchemaAssociation {
        uri: uri.to_owned(),
        file_match: globs.iter().map(|g| (*g).to_owned()).collect(),
    };
    settings.schemas = vec![
        entry(&one, &["ci/*.yaml"]),
        entry(&two, &["ci/**", "!ci/skip/*"]),
        entry(&missing, &["gone/*.yaml"]),
        entry("https://example.com/none.json", &[]),
    ];
    let associations = Associations::from_settings(&settings, &Workspace::default());
    let service = SchemaService::new(Loader::default());

    // one match: the schema itself, shared between calls
    let only = associations
        .for_resource("file:///w/gone/a.yaml")
        .expect("matches");
    assert_eq!(only.source, Source::Settings);
    let missing_schema = service.resolve(&only, "file:///w/gone/a.yaml");
    assert_eq!(missing_schema.uri.as_str(), missing);
    let errors = &missing_schema
        .outcome
        .as_ref()
        .as_ref()
        .expect("resolved")
        .errors;
    assert!(errors[0].message.ends_with("No content."), "{errors:?}");
    assert!(Arc::ptr_eq(
        &missing_schema.outcome,
        &service.resolve(&only, "file:///w/gone/a.yaml").outcome
    ));

    // two matches: a combined schema; the second file has its own, the files are not read again
    let both = associations
        .for_resource("file:///w/ci/a.yaml")
        .expect("matches");
    assert_eq!(both.schemas.len(), 2);
    let combined = service.resolve(&both, "file:///w/ci/a.yaml");
    assert!(
        combined
            .uri
            .as_str()
            .starts_with("schemaservice://combinedSchema/file%3A%2F%2F%2Fw%2Fci%2Fa.yaml")
    );
    let resolved = combined.outcome.as_ref().as_ref().expect("resolved");
    assert!(resolved.errors.is_empty(), "{:?}", resolved.errors);
    assert!(Arc::ptr_eq(
        &combined.outcome,
        &service.resolve(&both, "file:///w/ci/a.yaml").outcome
    ));

    // the negation removes the second schema
    assert!(
        associations
            .for_resource("file:///w/ci/skip/a.yaml")
            .is_none()
    );
    let nested = associations
        .for_resource("file:///w/ci/sub/a.yaml")
        .expect("matches");
    assert_eq!(nested.schemas.len(), 1);
    assert!(
        associations
            .for_resource("file:///w/other/a.yaml")
            .is_none()
    );

    service.clear();
    assert!(!Arc::ptr_eq(
        &combined.outcome,
        &service.resolve(&both, "file:///w/ci/a.yaml").outcome
    ));
    std::fs::remove_dir_all(&dir).expect("clean up");
}
