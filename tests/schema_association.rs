//! Which schema applies to which YAML document (spec: schema-association), against the built binary. The expected
//! diagnostics are what yaml-language-server 2.0.0 publishes for the same files and settings (tools/parity-style run of
//! both servers over these scenarios: identical output).

mod common;

use std::path::PathBuf;

use common::Client;
use serde_json::{Value, json};

const SCHEMA_A: &str =
    r#"{"title": "A schema", "type": "object", "properties": {"n": {"type": "string"}}}"#;
const SCHEMA_B: &str =
    r#"{"title": "B schema", "type": "object", "properties": {"n": {"type": "integer"}}}"#;
const KUBERNETES_SCHEMA: &str = r#"{"type": "object", "properties": {"kind": {"type": "string"}}}"#;

/// A workspace root with the schemas `schema.json` (B), `a/schema.json` (A), `b/schema.json` (B), `other.json` (A).
struct Workspace {
    root: PathBuf,
}

impl Workspace {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("oxyaml-assoc-{name}-{}", std::process::id()));
        for (file, text) in [
            ("schema.json", SCHEMA_B),
            ("a/schema.json", SCHEMA_A),
            ("b/schema.json", SCHEMA_B),
            ("other.json", SCHEMA_A),
        ] {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            std::fs::write(path, text).expect("schema file");
        }
        Self { root }
    }

    fn uri(&self, relative: &str) -> String {
        url::Url::from_file_path(self.root.join(relative))
            .expect("workspace file URI")
            .to_string()
    }

    /// Opens each document of a client with the two folders `a` and `b` and `yaml` as settings; the diagnostics
    /// of each as `[startLine, startCol, endLine, endCol, source, message]`, and the URLs asked of the client
    /// through `vscode/content` (answered with `content`).
    fn run(
        &self,
        yaml: &Value,
        content: Option<&str>,
        docs: &[(&str, &str)],
    ) -> (Vec<Value>, Vec<String>) {
        let mut client = Client::spawn(&["--stdio"]);
        client.initialize_with(
            &json!({
                "rootUri": self.uri("").trim_end_matches('/'),
                "workspaceFolders": [
                    {"name": "a", "uri": self.uri("a")},
                    {"name": "b", "uri": self.uri("b")},
                ],
            }),
            &json!({"workspace": {"configuration": true, "workspaceFolders": true}}),
        );
        client.notify("initialized", &json!({}));
        let pull = next_request(&client, "workspace/configuration");
        let mut yaml = yaml.clone();
        yaml["schemaStore"] = json!({"enable": false});
        yaml["kubernetesCRDStore"] = json!({"enable": false});
        client.respond(&pull, &json!([yaml, {}, {}, {}]));
        if content.is_some() {
            client.notify("yaml/registerContentRequest", &json!({}));
        }
        let (mut results, mut requested) = (Vec::new(), Vec::new());
        for (relative, text) in docs {
            let uri = self.uri(relative);
            client.notify(
                "textDocument/didOpen",
                &json!({"textDocument": {"uri": uri, "languageId": "yaml", "version": 1, "text": text}}),
            );
            loop {
                let message = client.recv();
                if message["method"] == "vscode/content" {
                    requested.push(message["params"][0].as_str().unwrap_or("").to_owned());
                    client.respond(&message, &json!(content.unwrap_or("")));
                } else if message["method"] == "textDocument/publishDiagnostics"
                    && message["params"]["uri"] == uri.as_str()
                {
                    results.push(self.summary(&message["params"]["diagnostics"]));
                    break;
                }
            }
        }
        (results, requested)
    }

    fn summary(&self, diagnostics: &Value) -> Value {
        let root = self.root.display().to_string();
        let root_forward = root.replace('\\', "/");
        let root_windows_fs = if root.as_bytes().get(1) == Some(&b':') {
            format!("{}{}", root[..1].to_ascii_lowercase(), &root[1..])
        } else {
            root.clone()
        };
        let root_vscode_uri = if root_forward.as_bytes().get(1) == Some(&b':') {
            format!(
                "/{}{}",
                root_forward[..1].to_ascii_lowercase(),
                &root_forward[1..]
            )
        } else {
            root_forward.clone()
        };
        let rows: Vec<Value> = diagnostics
            .as_array()
            .into_iter()
            .flatten()
            .map(|d| {
                let (s, e) = (&d["range"]["start"], &d["range"]["end"]);
                let message = d["message"]
                    .as_str()
                    .unwrap_or("")
                    .replace(&root, "<ws>")
                    .replace(&root_windows_fs, "<ws>")
                    .replace(&root_forward, "<ws>")
                    .replace(&root_vscode_uri, "<ws>");
                json!([
                    s["line"],
                    s["character"],
                    e["line"],
                    e["character"],
                    d["source"],
                    message,
                ])
            })
            .collect();
        Value::Array(rows)
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn next_request(client: &Client, method: &str) -> Value {
    loop {
        let message = client.recv();
        if message["method"] == method && message.get("id").is_some() {
            return message;
        }
    }
}

const K8S_BASE: &str = "https://raw.githubusercontent.com/yannh/kubernetes-json-schema/master";

#[test]
fn kubernetes_keyword_uses_the_configured_version_or_the_default() {
    let ws = Workspace::new("k8s");
    let schemas = json!({"kubernetes": ["k8s/**"]});
    let docs = [("k8s/a.yaml", "kind: 1")];
    let (found, requested) = ws.run(
        &json!({"schemas": schemas, "kubernetesVersion": "1.33.0"}),
        Some(KUBERNETES_SCHEMA),
        &docs,
    );
    let url = format!("{K8S_BASE}/v1.33.0-standalone-strict/all.json");
    assert_eq!(requested, std::slice::from_ref(&url));
    assert_eq!(
        found,
        [json!([[
            0,
            6,
            0,
            7,
            format!("yaml-schema: {url}"),
            "Incorrect type. Expected \"string\"."
        ]])]
    );

    // no version: yls's default; a file outside the glob: no request, no diagnostics
    let (_, requested) = ws.run(
        &json!({"schemas": schemas}),
        Some(KUBERNETES_SCHEMA),
        &[("k8s/a.yaml", "kind: 1\n")],
    );
    assert_eq!(
        requested,
        [format!("{K8S_BASE}/v1.34.1-standalone-strict/all.json")]
    );
    let (found, requested) = ws.run(
        &json!({"schemas": schemas, "kubernetesVersion": "1.33.0"}),
        Some(KUBERNETES_SCHEMA),
        &[("other/a.yaml", "kind: 1")],
    );
    assert_eq!((found, requested), (vec![json!([])], Vec::<String>::new()));
}

#[test]
fn relative_schema_paths_resolve_against_the_workspace_folders() {
    let ws = Workspace::new("folders");
    let a = json!([[
        0,
        3,
        0,
        4,
        "yaml-schema: A schema",
        "Incorrect type. Expected \"string\"."
    ]]);
    let b = json!([[
        0,
        3,
        0,
        4,
        "yaml-schema: B schema",
        "Incorrect type. Expected \"integer\"."
    ]]);
    // a path starting with a folder's name is inside that folder
    let yaml = json!({"schemas": {"a/schema.json": ["a/*.yml"], "b/schema.json": ["b/*.yml"]}});
    let (found, _) = ws.run(&yaml, None, &[("a/x.yml", "n: 1"), ("b/x.yml", "n: x")]);
    assert_eq!(found, [a, b.clone()]);
    // any other relative path is inside the workspace root
    let yaml = json!({"schemas": {"./schema.json": ["b/*.yml"]}});
    let (found, _) = ws.run(&yaml, None, &[("b/x.yml", "n: x\n")]);
    assert_eq!(found, [b]);
}

#[test]
fn a_modeline_applies_only_to_the_document_whose_header_comments_hold_it() {
    let ws = Workspace::new("modeline-docs");
    let b = |line: u64| {
        json!([[
            line,
            3,
            line,
            4,
            "yaml-schema: B schema",
            "Incorrect type. Expected \"integer\"."
        ]])
    };
    let (found, _) = ws.run(
        &json!({}),
        None,
        &[
            // second document, no trailing newline
            (
                "x.yaml",
                "a: 1\n---\n# yaml-language-server: $schema=schema.json\nn: x",
            ),
            // first document only
            (
                "y.yaml",
                "# yaml-language-server: $schema=schema.json\nn: x\n---\nn: x",
            ),
            // above the `---` of the second document it is a comment of the first
            (
                "z.yaml",
                "a: 1\n# yaml-language-server: $schema=schema.json\n---\nn: x",
            ),
        ],
    );
    assert_eq!(found, [b(3), b(1), json!([])]);
}

#[test]
fn a_modeline_wins_over_a_settings_glob() {
    let ws = Workspace::new("modeline-wins");
    let yaml = json!({"schemas": {"a/schema.json": ["*.yaml"]}});
    let (found, _) = ws.run(
        &yaml,
        None,
        &[
            (
                "m.yaml",
                "# yaml-language-server: $schema=schema.json\nn: x",
            ),
            ("g.yaml", "n: 1"),
        ],
    );
    assert_eq!(
        found,
        [
            json!([[
                1,
                3,
                1,
                4,
                "yaml-schema: B schema",
                "Incorrect type. Expected \"integer\"."
            ]]),
            json!([[
                0,
                3,
                0,
                4,
                "yaml-schema: A schema",
                "Incorrect type. Expected \"string\"."
            ]]),
        ]
    );
}

#[test]
fn disable_schema_detection_keeps_modelines() {
    let ws = Workspace::new("disable");
    let yaml =
        json!({"schemas": {"a/schema.json": ["*.yaml"]}, "disableSchemaDetection": ["d/*.yaml"]});
    let (found, _) = ws.run(
        &yaml,
        None,
        &[
            (
                "d/m.yaml",
                "# yaml-language-server: $schema=../schema.json\nn: x",
            ),
            ("d/g.yaml", "n: 1"),
            ("e/g.yaml", "n: 1"),
        ],
    );
    assert_eq!(
        found,
        [
            json!([[
                1,
                3,
                1,
                4,
                "yaml-schema: B schema",
                "Incorrect type. Expected \"integer\"."
            ]]),
            json!([]),
            json!([[
                0,
                3,
                0,
                4,
                "yaml-schema: A schema",
                "Incorrect type. Expected \"string\"."
            ]]),
        ]
    );
}

#[test]
fn inline_dollar_schema_and_the_none_modeline() {
    let ws = Workspace::new("inline");
    let a = json!([[
        1,
        3,
        1,
        4,
        "yaml-schema: A schema",
        "Incorrect type. Expected \"string\"."
    ]]);
    let (found, _) = ws.run(
        &json!({}),
        None,
        &[
            ("i.yaml", "$schema: other.json\nn: 1\n"),
            (
                "j.yaml",
                "# yaml-language-server: $schema=none\n$schema: other.json\nn: 1\n",
            ),
            ("k.yaml", "# $schema: other.json\nn: 1"),
            (
                "l.yaml",
                "# yaml-language-server: $schema=missing.json\nn: 1\n",
            ),
        ],
    );
    assert_eq!(
        found,
        [
            a.clone(),
            json!([]),
            a,
            json!([[
                1,
                0,
                1,
                1,
                "YAML",
                format!(
                    "Unable to load schema from '<ws>{}missing.json': No content.",
                    std::path::MAIN_SEPARATOR
                )
            ]]),
        ]
    );
}
