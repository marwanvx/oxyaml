//! Association from `yaml.schemas` to schema files, and the cache of resolved schemas.

use std::sync::Arc;

use oxyaml_resolver::{
    Associations, CrdCatalog, Loader, ResolveAttempt, SchemaId, SchemaService, Source, Waiter,
    Workspace,
};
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
fn oversized_file_schema_is_unloadable() {
    let dir = std::env::temp_dir().join(format!("oxyaml-file-limit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let uri = schema_file(&dir, "large.json", "{}");
    std::fs::OpenOptions::new()
        .write(true)
        .open(dir.join("large.json"))
        .unwrap()
        .set_len(64 * 1024 * 1024 + 1)
        .unwrap();
    let loaded =
        oxyaml_schema::SchemaLoader::load(&Loader::default(), &SchemaId::new(uri.as_str()));
    std::fs::remove_dir_all(dir).unwrap();
    assert!(
        loaded.is_ok_and(|content| content.is_empty()),
        "oversized schema was loaded"
    );
}

#[cfg(unix)]
#[test]
fn fifo_schema_is_unloadable_without_waiting_for_a_writer() {
    let dir = std::env::temp_dir().join(format!("oxyaml-fifo-schema-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("schema.json");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let uri = url::Url::from_file_path(path).unwrap();
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let id = SchemaId::new(uri.as_str());
        let _ = send.send(oxyaml_schema::SchemaLoader::load(&Loader::default(), &id));
    });
    let result = receive.recv_timeout(std::time::Duration::from_secs(2));
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(
        result
            .expect("FIFO opened and waited for a writer")
            .unwrap(),
        ""
    );
}

#[test]
fn kubernetes_fields_cannot_change_the_crd_url_structure() {
    struct KubernetesLoader;
    impl oxyaml_schema::SchemaLoader for KubernetesLoader {
        fn load(&self, _: &SchemaId) -> Result<String, oxyaml_schema::LoadError> {
            Ok("{}".to_owned())
        }
    }

    let settings = Settings {
        schemas: vec![SchemaAssociation {
            uri: "kubernetes".into(),
            file_match: vec!["*.yaml".into()],
        }],
        ..Settings::default()
    };
    let associations = Associations::from_settings(&settings, &Workspace::default());
    let service = SchemaService::new(KubernetesLoader);
    let catalog = CrdCatalog::new("https://example.test/crds".into());
    let resource = "file:///test.yaml";
    let kubernetes = associations.for_resource(resource).unwrap().schemas;
    for (api_version, kind) in [
        ("example.test/v1", "Invalid?Kind"),
        ("example.test/v1", "Invalid#Kind"),
        ("example..test/v1", "Kind"),
        ("example.test/v1", "Invalid/../Kind"),
        ("example.test/v1", r"Invalid\..\Kind"),
    ] {
        let parsed = oxyaml_syntax::parse(
            &format!("apiVersion: '{api_version}'\nkind: '{kind}'\n"),
            &oxyaml_syntax::ParseOptions::default(),
        );
        let association = service
            .associate(
                &associations,
                resource,
                &parsed.documents[0],
                Some(&catalog),
            )
            .unwrap();
        assert_eq!(association.schemas, kubernetes, "{api_version} {kind}");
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

#[test]
fn reset_schema_clears_transitive_dependents_and_content_cache() {
    let dir = std::env::temp_dir().join(format!("oxyaml-reset-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let leaf = schema_file(&dir, "leaf.json", r#"{"type": "string"}"#);
    let _mid = schema_file(&dir, "mid.json", r#"{"$ref": "./leaf.json"}"#);
    let root = schema_file(
        &dir,
        "root.json",
        r#"{"type": "object", "properties": {"a": {"$ref": "./mid.json"}}}"#,
    );
    let unused = schema_file(&dir, "unused.json", r#"{"type": "object"}"#);

    let settings = Settings {
        schemas: vec![
            SchemaAssociation {
                uri: root.clone(),
                file_match: vec!["a/*.yaml".to_owned()],
            },
            SchemaAssociation {
                uri: unused.clone(),
                file_match: vec!["unused/*.yaml".to_owned()],
            },
        ],
        ..Settings::default()
    };
    let associations = Associations::from_settings(&settings, &Workspace::default());
    let service = SchemaService::new(Loader::default());
    let assoc = associations
        .for_resource("file:///w/a/doc.yaml")
        .expect("matches");

    let first = service.resolve(&assoc, "file:///w/a/doc.yaml");
    assert_eq!(first.outcome.as_ref().as_ref().unwrap().errors, []);

    // Unrelated or uncached URIs do not reset anything.
    assert!(!service.reset_schema(&SchemaId::new("file:///w/other.txt")));
    assert!(!service.reset_schema(&SchemaId::new(&unused)));

    // Updating the transitive leaf on disk and resetting it clears root and content_cache.
    std::fs::write(dir.join("leaf.json"), r#"{"type": "integer"}"#).expect("update leaf");
    assert!(service.reset_schema(&SchemaId::new(&leaf)));
    let second = service.resolve(&assoc, "file:///w/a/doc.yaml");
    assert!(!Arc::ptr_eq(&first.outcome, &second.outcome));
    let resolved = second.outcome.as_ref().as_ref().unwrap();
    let prop_a = resolved
        .schema
        .get_section(&["a"], &|_, _| false)
        .expect("a section");
    let oxyaml_schema::Section::Schema(prop_a_ref) = prop_a else {
        panic!("expected schema object for properties.a");
    };
    assert_eq!(
        resolved.schema.node(prop_a_ref).get_str("type"),
        Some("integer")
    );

    // Verify `try_resolve` deduplicates waiters and `reset_schema` discards in-flight waiters.
    let waiter1 = Waiter {
        resource: "file:///w/a/doc1.yaml".to_owned(),
        document_id: 1,
    };
    let waiter2 = Waiter {
        resource: "file:///w/a/doc2.yaml".to_owned(),
        document_id: 2,
    };
    assert!(service.reset_schema(&SchemaId::new(&root)));
    let ResolveAttempt::Pending(Some(task)) =
        service.try_resolve(&assoc, "file:///w/a/doc1.yaml", &waiter1)
    else {
        panic!("expected fetch task for first waiter");
    };
    match service.try_resolve(&assoc, "file:///w/a/doc2.yaml", &waiter2) {
        ResolveAttempt::Pending(None) => {}
        _ => panic!("expected deduplicated pending without task"),
    }
    // Resetting while the fetch is in flight drops the old slot so `run_fetch` returns no waiters.
    assert!(service.reset_schema(&SchemaId::new(&root)));
    assert_eq!(service.run_fetch(&task), []);

    // Fresh fetch returns both waiters and makes the slot ready.
    let ResolveAttempt::Pending(Some(task)) =
        service.try_resolve(&assoc, "file:///w/a/doc1.yaml", &waiter1)
    else {
        panic!("expected fresh fetch task");
    };
    assert!(matches!(
        service.try_resolve(&assoc, "file:///w/a/doc2.yaml", &waiter2),
        ResolveAttempt::Pending(None)
    ));
    assert_eq!(service.run_fetch(&task), vec![waiter1.clone(), waiter2]);
    assert!(matches!(
        service.try_resolve(&assoc, "file:///w/a/doc1.yaml", &waiter1),
        ResolveAttempt::Ready(_)
    ));

    std::fs::remove_dir_all(&dir).expect("clean up");
}
