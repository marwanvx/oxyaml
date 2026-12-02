//! Priorities, Kubernetes paths and the order modeline, `$schema`, custom provider, globs of `Associations`.

use oxyaml_resolver::{Association, Associations, Priority, Registration, SchemaUri, Source};
use oxyaml_syntax::{ParseOptions, parse};

fn registration(uri: &str, globs: &[&str], priority: Priority) -> Registration {
    Registration {
        uri: SchemaUri::new(uri),
        file_match: globs.iter().map(|g| (*g).to_owned()).collect(),
        priority,
    }
}

fn first(text: &str, associations: &Associations, custom: Option<&str>) -> Option<Association> {
    let file = parse(text, &ParseOptions::default());
    associations.for_document("file:///w/a.yaml", &file.documents[0], || {
        custom.map(|uri| Association {
            schemas: vec![SchemaUri::new(uri)],
            source: Source::Settings,
        })
    })
}

#[test]
fn the_highest_priority_wins_and_equal_ones_combine() {
    let associations = Associations::new([
        registration("https://x/store.json", &["*.yaml"], Priority(1)),
        registration("https://x/one.json", &["*.yaml"], Priority::SETTINGS),
        registration("https://x/two.json", &["a.yaml"], Priority::SETTINGS),
        registration(
            "vscode://schemas/empty",
            &["b.yaml"],
            Priority::DETECTION_DISABLED,
        ),
        registration("https://x/three.json", &["b.yaml"], Priority::SETTINGS),
    ]);
    let schemas = |resource| associations.for_resource(resource).map(|a| a.schemas);
    assert_eq!(
        schemas("file:///w/a.yaml"),
        Some(vec![
            SchemaUri::new("https://x/one.json"),
            SchemaUri::new("https://x/two.json")
        ])
    );
    assert_eq!(
        schemas("file:///w/b.yaml"),
        Some(vec![SchemaUri::new("vscode://schemas/empty")])
    );
    assert_eq!(schemas("file:///w/c.txt"), None);
}

#[test]
fn kubernetes_associations_make_their_globs_kubernetes_paths() {
    let associations = Associations::new([
        registration(
            "https://raw.githubusercontent.com/yannh/kubernetes-json-schema/master/v1.30.0-standalone-strict/all.json",
            &["k8s/*.yaml"],
            Priority::SETTINGS,
        ),
        registration(
            "https://x/other.json",
            &["other/*.yaml"],
            Priority::SETTINGS,
        ),
    ]);
    assert!(associations.is_kubernetes_document("file:///w/k8s/a.yaml"));
    assert!(!associations.is_kubernetes_document("file:///w/other/a.yaml"));
}

#[test]
fn modeline_then_dollar_schema_then_custom_provider_then_globs() {
    let associations = Associations::new([registration(
        "https://x/glob.json",
        &["*.yaml"],
        Priority::SETTINGS,
    )]);
    let schemas = |text, custom| first(text, &associations, custom).map(|a| (a.schemas, a.source));
    let modeline = "# yaml-language-server: $schema=m.json\n$schema: d.json\n";
    assert_eq!(
        schemas(modeline, Some("p")),
        Some((vec![SchemaUri::new("file:///w/m.json")], Source::Modeline))
    );
    assert_eq!(
        schemas("$schema: ../d.json\n", Some("p")),
        Some((vec![SchemaUri::new("file:///d.json")], Source::Inline))
    );
    assert_eq!(
        schemas("a: 1\n", Some("p")),
        Some((vec![SchemaUri::new("p")], Source::Settings))
    );
    assert_eq!(
        schemas("a: 1\n", None),
        Some((
            vec![SchemaUri::new("https://x/glob.json")],
            Source::Settings
        ))
    );
    // `none` switches the schema off, the globs are not tried
    assert_eq!(
        schemas("# yaml-language-server: $schema=None\na: 1\n", None),
        None
    );
}

#[test]
fn modelines_keep_their_spelling_while_registered_schemas_expose_their_normalized_id() {
    let original = "https://EXAMPLE.com/schema.json#";
    let normalized = "https://example.com/schema.json";
    let associations = Associations::new([registration(original, &["*.yaml"], Priority::SETTINGS)]);
    let modeline = first(
        &format!("# $schema: {original}\na: 1\n"),
        &associations,
        None,
    )
    .expect("modeline association");
    let registered = first("a: 1\n", &associations, None).expect("registered association");
    assert_eq!(modeline.schemas[0].as_str(), original);
    assert_eq!(registered.schemas[0].as_str(), normalized);
    assert_eq!(modeline.schemas[0].id(), registered.schemas[0].id());
}
