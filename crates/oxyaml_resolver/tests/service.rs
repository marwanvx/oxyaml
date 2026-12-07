//! Association from `yaml.schemas` to schema files, and the cache of resolved schemas.

use std::sync::Arc;
use std::time::Duration;

fn test_timeout() -> Duration {
    let secs = std::env::var("OXYAML_TEST_TIMEOUT_SECS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(60);
    Duration::from_secs(secs)
}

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
    let result = receive.recv_timeout(test_timeout());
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
fn parallel_workers_share_a_compiled_schema() {
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use oxyaml_resolver::{Association, SchemaUri};
    use oxyaml_schema::{LoadError, SchemaLoader};

    #[derive(Default)]
    struct CountingLoader(AtomicUsize);

    impl SchemaLoader for CountingLoader {
        fn load(&self, _: &SchemaId) -> Result<String, LoadError> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(r#"{"type":"object"}"#.to_owned())
        }
    }

    let service = SchemaService::new(CountingLoader::default());
    let association = Association {
        schemas: vec![SchemaUri::new("https://example.test/schema.json")],
        source: Source::Settings,
    };
    let files = [
        "file:///work/a.yaml",
        "file:///work/b.yaml",
        "file:///work/c.yaml",
    ];
    let start = Barrier::new(files.len());
    std::thread::scope(|scope| {
        let outcomes = files.map(|file| {
            let (start, service, association) = (&start, &service, &association);
            scope.spawn(move || {
                start.wait();
                service.resolve(association, file).outcome
            })
        });
        let [first, second, third] = outcomes.map(|worker| worker.join().unwrap());
        assert!(
            first
                .as_ref()
                .as_ref()
                .is_ok_and(|schema| schema.errors.is_empty())
        );
        assert!(Arc::ptr_eq(&first, &second));
        assert!(Arc::ptr_eq(&first, &third));
    });
    assert_eq!(service.loader().0.load(Ordering::Relaxed), 1);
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
    let schema = &resolved.schema;
    let oxyaml_schema::Val::Obj(schema_root) = schema.root() else {
        panic!("expected a schema object");
    };
    let Some(oxyaml_schema::Val::Obj(properties)) = schema.node(*schema_root).get("properties")
    else {
        panic!("expected properties");
    };
    let Some(oxyaml_schema::Val::Obj(prop_a)) = schema.node(*properties).get("a") else {
        panic!("expected properties.a");
    };
    assert_eq!(schema.node(*prop_a).get_str("type"), Some("integer"));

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

#[test]
fn a_panicking_fetch_completes_the_slot_and_releases_waiters() {
    use oxyaml_schema::{LoadError, SchemaLoader};

    struct PanickingLoader;
    impl SchemaLoader for PanickingLoader {
        fn load(&self, _: &SchemaId) -> Result<String, LoadError> {
            panic!("simulated schema loader panic");
        }
    }

    let service = SchemaService::new(PanickingLoader);
    let association = oxyaml_resolver::Association {
        schemas: vec![oxyaml_resolver::SchemaUri::new(
            "https://example.test/schema.json",
        )],
        source: Source::Settings,
    };
    let waiter = Waiter {
        resource: "file:///work/a.yaml".to_owned(),
        document_id: 1,
    };
    let ResolveAttempt::Pending(Some(task)) =
        service.try_resolve(&association, &waiter.resource, &waiter)
    else {
        panic!("the uncached schema needs fetching");
    };
    assert_eq!(
        service.run_fetch(&task).as_slice(),
        std::slice::from_ref(&waiter)
    );
    let ResolveAttempt::Ready(resolved) =
        service.try_resolve(&association, &waiter.resource, &waiter)
    else {
        panic!("the slot stayed pending after its fetch panicked");
    };
    assert!(resolved.outcome.is_err());
}

#[test]
fn a_push_waiter_is_woken_when_a_blocking_request_started_the_load() {
    use std::sync::mpsc::{Sender, SyncSender, channel, sync_channel};

    use oxyaml_schema::{LoadError, SchemaLoader};

    struct BlockingLoader {
        started: Sender<SyncSender<()>>,
        timeout: Duration,
    }
    impl SchemaLoader for BlockingLoader {
        fn load(&self, _: &SchemaId) -> Result<String, LoadError> {
            let (release, wait) = sync_channel(1);
            self.started.send(release).unwrap();
            wait.recv_timeout(self.timeout)
                .expect("release the schema load");
            Ok("{}".to_owned())
        }
    }

    let timeout = test_timeout();
    let (started, loading) = channel();
    let service = SchemaService::new(BlockingLoader { started, timeout });
    let association = oxyaml_resolver::Association {
        schemas: vec![oxyaml_resolver::SchemaUri::new(
            "https://example.test/schema.json",
        )],
        source: Source::Settings,
    };
    let waiter = Waiter {
        resource: "file:///work/a.yaml".to_owned(),
        document_id: 1,
    };
    std::thread::scope(|scope| {
        let blocking = scope.spawn(|| service.resolve(&association, &waiter.resource));
        let release = loading.recv_timeout(timeout).expect("schema load started");
        let attempt = service.try_resolve(&association, &waiter.resource, &waiter);
        release.send(()).unwrap();
        let resolved = blocking.join().unwrap();
        let ResolveAttempt::Pending(Some(task)) = attempt else {
            panic!("the first push waiter needs a fetch task to receive a wakeup");
        };
        assert_eq!(
            service.run_fetch(&task).as_slice(),
            std::slice::from_ref(&waiter)
        );
        assert!(resolved.outcome.is_ok());
    });
}

#[test]
fn local_crd_associates_and_validates() {
    let dir = std::env::temp_dir().join(format!("oxyaml-local-crd-svc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("crds")).unwrap();
    std::fs::write(
        dir.join("crds/cert.yaml"),
        r"apiVersion: apiextensions.k8s.io/v1
kind: CustomResourceDefinition
spec:
  group: cert-manager.io
  names:
    kind: Certificate
  versions:
    - name: v1
      schema:
        openAPIV3Schema:
          type: object
          properties:
            spec:
              type: object
              properties:
                secretName:
                  type: string
",
    )
    .unwrap();
    let root = url::Url::from_directory_path(&dir).unwrap();
    let workspace = oxyaml_resolver::Workspace::new(Some(root.as_str()), Vec::new());
    let crds = oxyaml_resolver::LocalCrds::load(&["crds/*.yaml".to_owned()], &workspace);
    assert_eq!(crds.schemas.len(), 1, "warnings: {:?}", crds.warnings);
    let catalog = CrdCatalog::with_local(None, &crds.schemas);
    let service = SchemaService::new(Loader::default().with_local_crds(crds.schemas));
    let settings = Settings {
        schemas: vec![SchemaAssociation {
            uri: "kubernetes".into(),
            file_match: vec!["manifests/*.yaml".into()],
        }],
        ..Settings::default()
    };
    let associations = Associations::from_settings(&settings, &workspace);
    let resource = format!("{root}manifests/cert.yaml");
    let parsed = oxyaml_syntax::parse(
        "apiVersion: cert-manager.io/v1\nkind: Certificate\nspec:\n  secretName: 123\n  extra: 1\n",
        &oxyaml_syntax::ParseOptions::default(),
    );
    let association = service
        .associate(
            &associations,
            &resource,
            &parsed.documents[0],
            Some(&catalog),
        )
        .expect("associated");
    let resolved = service.resolve(&association, &resource);
    let schema = resolved.outcome.as_ref().as_ref().unwrap();
    assert!(schema.errors.is_empty(), "{:?}", schema.errors);
    let mut validator = oxyaml_schema::Validator::new(
        &schema.schema,
        oxyaml_schema::ValidationOptions {
            is_kubernetes: true,
            disable_additional_properties: false,
        },
    );
    let problems = validator.validate(&parsed.documents[0].ast);
    assert_eq!(problems.len(), 2, "{problems:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
