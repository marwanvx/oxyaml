mod common;

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::OnceLock;

use common::Client;
use oxyaml_schema::{
    LoadError, ResolvedSchema, SchemaId, SchemaLoader, ValidationOptions, Validator, resolve_schema,
};
use oxyaml_syntax::{ParseOptions, parse};
use serde_json::{Value, json};
use url::Url;

const OFFLINE: &str = "schemaStore.enable = false\nkubernetesCRDStore.enable = false\n";
const DEPLOYMENT_SCHEMA: &str = r#"{
  "properties": {
    "spec": {"required": ["replicas"], "properties": {"replicas": {"type": "integer"}}}
  }
}"#;

struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("oxyaml-check-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }

    fn write(&self, path: &str, contents: &str) {
        let file = self.0.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }

    fn input(&self, args: &[&str]) -> Output {
        self.input_from("", args)
    }

    fn input_with_stdin(&self, args: &[&str], stdin: &str) -> Output {
        use std::io::Write;
        let mut child = Command::new(env!("CARGO_BIN_EXE_oxyaml"))
            .current_dir(&self.0)
            .arg("check")
            .args(args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    fn input_from(&self, cwd: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_oxyaml"))
            .current_dir(self.0.join(cwd))
            .arg("check")
            .args(args)
            .output()
            .unwrap()
    }

    fn deployment_schema(&self, pattern: &str) {
        self.write("deployment.json", DEPLOYMENT_SCHEMA);
        self.write(
            ".oxyaml.toml",
            &format!("{OFFLINE}\n[schemas]\n\"deployment.json\" = \"{pattern}\"\n"),
        );
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stdout(output: &Output, code: i32) -> &str {
    assert_eq!(
        output.status.code(),
        Some(code),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    std::str::from_utf8(&output.stdout).unwrap()
}

#[test]
fn invalid_deployment_reports_its_location_and_exits_one() {
    let project = Project::new("invalid-deployment");
    project.deployment_schema("/deployment.yaml");
    project.write(
        "deployment.yaml",
        "kind: Deployment\nspec:\n  replicas: \"two\"",
    );

    let output = project.input(&["."]);
    let text = stdout(&output, 1);
    assert!(text.contains("deployment.yaml:3:13: error: "), "{text}");
    assert!(text.contains("Expected \"integer\"."), "{text}");
}

#[test]
fn standard_input_is_checked_under_the_stdin_filename() {
    let project = Project::new("stdin");
    project.deployment_schema("/rendered/*.yaml");
    let rendered =
        "---\n# Source: demo/templates/deploy.yaml\nkind: Deployment\nspec:\n  replicas: \"two\"\n";

    let output =
        project.input_with_stdin(&["-", "--stdin-filename", "rendered/all.yaml"], rendered);
    let text = stdout(&output, 1).replace('\\', "/");
    assert!(text.contains("rendered/all.yaml:5:13: error: "), "{text}");
    assert!(text.contains("Checked 1 file, 1 error"), "{text}");

    // without a matching name the schema does not apply
    let output = project.input_with_stdin(&["-"], rendered);
    assert!(stdout(&output, 0).contains("Checked 1 file, 0 errors"));
}

#[test]
fn directory_walk_skips_helm_chart_templates() {
    let project = Project::new("helm");
    project.write(".oxyaml.toml", OFFLINE);
    project.write(
        "chart/Chart.yaml",
        "apiVersion: v2\nname: demo\nversion: 0.1.0\n",
    );
    project.write("chart/values.yaml", "replicas: 2\n");
    let template = "metadata:\n  labels:\n    {{- include \"demo.labels\" . | nindent 4 }}\n";
    project.write("chart/templates/deploy.yaml", template);
    // a templates directory outside a chart is ordinary YAML
    project.write("other/templates/bad.yaml", "a: [\n");

    let output = project.input(&[]);
    let text = stdout(&output, 1).replace('\\', "/");
    assert!(!text.contains("deploy.yaml"), "{text}");
    assert!(text.contains("other/templates/bad.yaml"), "{text}");
    assert!(text.contains("Checked 3 files"), "{text}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("skipped the templates of 1 Helm chart (chart/templates)"),
        "{stderr}"
    );

    // a template named on the command line is still checked
    let output = project.input(&["chart/templates/deploy.yaml"]);
    assert!(stdout(&output, 1).contains("deploy.yaml"));
}

#[test]
fn valid_files_report_a_summary_and_exit_zero() {
    let project = Project::new("valid");
    project.deployment_schema("/deployment.yaml");
    project.write(
        "deployment.yaml",
        "kind: Deployment\nspec:\n  replicas: 2\n",
    );

    let output = project.input(&["--format", "text", "deployment.yaml"]);
    assert!(stdout(&output, 0).contains("Checked 1 file, 0 errors"));
}

#[test]
fn directory_walk_respects_gitignore_and_checks_hidden_yaml() {
    let project = Project::new("walk");
    project.write(".oxyaml.toml", OFFLINE);
    project.write(".gitignore", "ignored/\n*.skip.yaml\n");
    project.write("ignored/bad.yaml", "bad: [");
    project.write("bad.skip.yaml", "bad: [");
    project.write(".git/bad.yaml", "bad: [");
    project.write("bad.txt", "bad: [");
    project.write(".github/workflows/build.yml", "jobs: [");
    project.write("values.YAML", "good: true\n");

    let output = project.input(&[]);
    let text = stdout(&output, 1);
    let workflow: PathBuf = [".github", "workflows", "build.yml"].iter().collect();
    assert!(text.contains(&workflow.display().to_string()), "{text}");
    assert!(text.contains("Checked 2 files,"), "{text}");
}

#[test]
fn directory_walk_does_not_use_dot_ignore() {
    let project = Project::new("dot-ignore");
    project.write(".oxyaml.toml", OFFLINE);
    project.write(".ignore", "*.yaml\n");
    project.write("bad.yaml", "bad: [");

    let output = project.input(&["."]);
    assert!(stdout(&output, 1).contains("bad.yaml:"));
}

#[test]
fn directory_walk_does_not_use_global_gitignore() {
    let project = Project::new("global-ignore");
    project.write(".oxyaml.toml", OFFLINE);
    project.write("global-ignore", "*.yaml\n");
    project.write("gitconfig", "[core]\nexcludesFile = global-ignore\n");
    project.write("bad.yaml", "bad: [");

    let output = Command::new(env!("CARGO_BIN_EXE_oxyaml"))
        .env("GIT_CONFIG_GLOBAL", project.0.join("gitconfig"))
        .current_dir(&project.0)
        .args(["check", "."])
        .output()
        .unwrap();
    assert!(stdout(&output, 1).contains("bad.yaml:"));
}

#[test]
fn explicit_paths_with_no_yaml_fail_visibly() {
    let project = Project::new("empty-walk");
    project.write(".oxyaml.toml", OFFLINE);
    project.write(".gitignore", "*.yaml\n");
    project.write("ignored.yaml", "ok: true\n");

    let output = project.input(&["."]);
    stdout(&output, 1);
    assert!(String::from_utf8_lossy(&output.stderr).contains("no YAML files found"));
    stdout(&project.input(&[]), 0);
}

#[test]
fn explicit_config_overrides_project_config_and_anchors_relative_schemas() {
    let project = Project::new("explicit-config");
    project.write(".oxyaml.toml", &format!("validate = false\n{OFFLINE}"));
    project.write("rules/deployment.json", DEPLOYMENT_SCHEMA);
    project.write(
        "rules/ci.toml",
        &format!(
            "[yaml]\n{OFFLINE}\n[yaml.schemas]\n\"deployment.json\" = \"/deployment.input\"\n"
        ),
    );
    project.write(
        "deployment.input",
        "kind: Deployment\nspec: {replicas: bad}",
    );

    let output = project.input(&["deployment.input"]);
    assert!(stdout(&output, 0).contains("Checked 1 file, 0 errors"));
    let output = project.input(&["--config", "rules/ci.toml", "deployment.input"]);
    assert!(stdout(&output, 1).contains("Expected \"integer\"."));
}

#[test]
fn default_config_is_found_from_a_subdirectory() {
    let project = Project::new("ancestor-config");
    project.deployment_schema("/deployment.yaml");
    project.write(
        "manifests/deployment.yaml",
        "kind: Deployment\nspec: {replicas: bad}",
    );

    let output = project.input_from("manifests", &[]);
    assert!(stdout(&output, 1).contains("Expected \"integer\"."));
}

#[test]
fn missing_explicit_path_fails_visibly() {
    let project = Project::new("missing");
    project.write(".oxyaml.toml", OFFLINE);
    let output = project.input(&["missing.yaml"]);
    stdout(&output, 1);
    assert!(String::from_utf8_lossy(&output.stderr).contains("missing.yaml"));
}

#[cfg(unix)]
#[test]
fn check_resolves_symlinked_directory_paths() {
    let project = Project::new("symlink-directory");
    let real = project.0.join("real");
    fs::create_dir(&real).unwrap();
    let alias = project.0.join("alias");
    std::os::unix::fs::symlink(&real, &alias).unwrap();
    project.write("real/.oxyaml.toml", OFFLINE);
    project.write("real/invalid.yaml", "a: [\n");

    let file = alias.join("invalid.yaml");
    let output = project.input_from("real", &["--format", "json", file.to_str().unwrap(), "."]);
    let report: Value = serde_json::from_str(stdout(&output, 1)).unwrap();
    let files = report.as_array().unwrap();
    assert_eq!(files.len(), 1, "{report}");
    assert_eq!(files[0]["path"], "invalid.yaml");

    let config = alias.join(".oxyaml.toml");
    let output = project.input_from(
        "real",
        &[
            "--format",
            "sarif",
            "--config",
            config.to_str().unwrap(),
            "invalid.yaml",
        ],
    );
    let report: Value = serde_json::from_str(stdout(&output, 1)).unwrap();
    let run = &report["runs"][0];
    assert_eq!(
        run["originalUriBaseIds"]["%SRCROOT%"]["uri"],
        Url::from_directory_path(real.canonicalize().unwrap())
            .unwrap()
            .as_str(),
    );
    let location = &run["results"][0]["locations"][0]["physicalLocation"]["artifactLocation"];
    assert_eq!(
        location,
        &json!({"uri": "invalid.yaml", "uriBaseId": "%SRCROOT%"})
    );
}

#[test]
fn large_local_schema_batch_checks_every_file_and_reports_in_path_order() {
    let project = Project::new("batch");
    project.deployment_schema("*.yaml");
    for i in 0..10_000 {
        let replicas = if i % 9_999 == 0 { "bad" } else { "3" };
        project.write(
            &format!("deployment-{i:04}.yaml"),
            &format!("kind: Deployment\nspec: {{replicas: {replicas}}}\n"),
        );
    }

    let output = project.input(&["deployment-9999.yaml", ".", "deployment-0000.yaml"]);
    let text = stdout(&output, 1);
    let mut lines = text.lines();
    assert!(lines.next().unwrap().starts_with("deployment-0000.yaml:"));
    assert!(lines.next().unwrap().starts_with("deployment-9999.yaml:"));
    assert_eq!(lines.next(), Some("Checked 10000 files, 2 errors"));
    assert_eq!(lines.next(), None);
}

#[test]
fn corpus_diagnostics_match_server_publications_with_the_same_settings() {
    let project = Project::new("parity");
    let fixtures = [
        (
            "broken-duplicate.yaml",
            include_str!("../tools/corpus/broken/07-duplicate-key.yaml"),
        ),
        (
            "broken-multidoc.yaml",
            include_str!("../tools/corpus/broken/26-error-in-second-document.yaml"),
        ),
        (
            "unicode.yaml",
            include_str!("../tools/corpus/unicode/08-flow-multibyte-keys.yaml"),
        ),
        (
            "deployment.yaml",
            include_str!(
                "../tools/corpus/smoke/k8s-website/content/en/examples/application/ssa/nginx-deployment-no-replicas.yaml"
            ),
        ),
    ];
    project.write("deployment.json", DEPLOYMENT_SCHEMA);
    project.write(
        ".oxyaml.toml",
        &format!("{OFFLINE}\nstyle.flowSequence = \"forbid\"\n[schemas]\n\"deployment.json\" = \"/deployment.yaml\"\n"),
    );
    let mut client = Client::spawn(&["--stdio"]);
    client.initialize_with(
        &json!({
            "rootUri": Url::from_file_path(&project.0).unwrap(),
            "initializationOptions": {"yaml": {
                "schemaStore": {"enable": false},
                "kubernetesCRDStore": {"enable": false},
                "schemas": {"deployment.json": "/deployment.yaml"},
                "style": {"flowSequence": "forbid"},
            }},
        }),
        &json!({"general": {"positionEncodings": ["utf-16"]}}),
    );
    client.notify("initialized", &json!({}));

    for (name, source) in fixtures {
        project.write(name, source);
        let uri = Url::from_file_path(project.0.join(name)).unwrap();
        client.notify(
            "textDocument/didOpen",
            &json!({"textDocument": {"uri": uri, "languageId": "yaml", "version": 1, "text": source}}),
        );
        let diagnostics = loop {
            let message = client.recv();
            if message["method"] == "textDocument/publishDiagnostics"
                && message["params"]["uri"] == uri.as_str()
            {
                break message["params"]["diagnostics"].as_array().unwrap().clone();
            }
        };
        let output = project.input(&[name]);
        let has_errors = diagnostics
            .iter()
            .any(|diagnostic| diagnostic["severity"] == 1);
        let text = stdout(&output, i32::from(has_errors));
        let (actual, _summary) = text.trim_end().rsplit_once('\n').unwrap_or(("", text));
        let expected: String = diagnostics
            .iter()
            .map(|diagnostic| published_line(name, diagnostic))
            .collect();
        assert_eq!(actual, expected.trim_end_matches('\n'), "{name}");
    }
    client.shutdown();
    client.exit();
    assert_eq!(client.wait_exit().code, Some(0));
}

fn published_line(path: &str, diagnostic: &Value) -> String {
    let start = &diagnostic["range"]["start"];
    let severity = match diagnostic["severity"].as_u64().unwrap() {
        1 => "error",
        2 => "warning",
        3 => "information",
        4 => "hint",
        other => panic!("unexpected severity {other}"),
    };
    format!(
        "{path}:{}:{}: {severity}: {}\n",
        start["line"].as_u64().unwrap() + 1,
        start["character"].as_u64().unwrap() + 1,
        diagnostic["message"].as_str().unwrap(),
    )
}

struct SarifSchemaLoader;

impl SchemaLoader for SarifSchemaLoader {
    fn load(&self, id: &SchemaId) -> Result<String, LoadError> {
        if id.as_str() == "file:///sarif-2.1.0.json" {
            return Ok(include_str!("fixtures/sarif-2.1.0.json").to_owned());
        }
        Err(LoadError::new(format!("unexpected schema URI {id}")))
    }
}

fn sarif_schema() -> &'static ResolvedSchema {
    static SCHEMA: OnceLock<ResolvedSchema> = OnceLock::new();
    SCHEMA.get_or_init(|| {
        resolve_schema(
            &SarifSchemaLoader,
            &SchemaId::new("file:///sarif-2.1.0.json"),
        )
        .expect("sarif-2.1.0.json resolves cleanly")
    })
}

fn assert_valid_sarif(text: &str) {
    let schema = sarif_schema();
    assert!(
        schema.errors.is_empty(),
        "schema resolve errors: {:?}",
        schema.errors
    );
    let parsed = parse(text, &ParseOptions::default());
    assert_eq!(parsed.documents.len(), 1);
    assert!(
        parsed.documents[0].errors.is_empty(),
        "SARIF parse errors: {:?}",
        parsed.documents[0].errors
    );
    let mut validator = Validator::new(&schema.schema, ValidationOptions::default());
    let problems = validator.validate(&parsed.documents[0].ast);
    assert!(
        !validator.limit_hit(),
        "SARIF schema validation hit work limit"
    );
    assert!(
        problems.is_empty(),
        "SARIF schema validation failed: {problems:#?}"
    );
}

fn normalize_file_uri(uri: &str) -> String {
    if cfg!(windows) {
        // yls encodes the drive colon in configured schema URIs.
        let url = Url::parse(uri).unwrap();
        let path = url.to_file_path().unwrap();
        let normalized = if url.path().ends_with('/') {
            Url::from_directory_path(path)
        } else {
            Url::from_file_path(path)
        };
        normalized.unwrap().as_str().to_ascii_lowercase()
    } else {
        uri.to_owned()
    }
}

fn setup_machine_output_fixture(project: &Project) {
    project.write(
        "deployment.json",
        r#"{
  "title": "Deployment",
  "properties": {
    "spec": {"required": ["replicas"], "properties": {"replicas": {"type": "integer"}}}
  }
}"#,
    );
    project.write(
        ".oxyaml.toml",
        &format!(
            "{OFFLINE}\nstyle.flowSequence = \"forbid\"\n[schemas]\n\"deployment.json\" = \"/deployment.yaml\"\n"
        ),
    );
    project.write(
        "deployment.yaml",
        "anchor: &unused 1\nkind: Deployment\nspec:\n  replicas: \"two\"\n",
    );
    project.write("sub/valid.yaml", "good: true\n");
    project.write("unicode.yaml", "note: \"😀\"\nitems: [1, 2]\n");
    project.write("unicode_line.yaml", "\"key😀\": [1]\n");
}

#[test]
fn json_output_snapshot_and_server_parity() {
    let project = Project::new("json-snapshot");
    setup_machine_output_fixture(&project);

    let output = project.input(&["--format", "json", "."]);
    let raw = stdout(&output, 1);
    let mut report: Value = serde_json::from_str(raw).unwrap();

    // Check exact diagnostic parity against `textDocument/publishDiagnostics`.
    let mut client = Client::spawn(&["--stdio"]);
    client.initialize_with(
        &json!({
            "rootUri": Url::from_file_path(&project.0).unwrap(),
            "initializationOptions": {"yaml": {
                "schemaStore": {"enable": false},
                "kubernetesCRDStore": {"enable": false},
                "schemas": {"deployment.json": "/deployment.yaml"},
                "style": {"flowSequence": "forbid"},
            }},
        }),
        &json!({"general": {"positionEncodings": ["utf-16"]}}),
    );
    client.notify("initialized", &json!({}));

    let root_prefix = normalize_file_uri(Url::from_directory_path(&project.0).unwrap().as_str());
    for file in report.as_array_mut().unwrap() {
        let rel = file["path"].as_str().unwrap();
        let disk_path = project.0.join(rel);
        let source = fs::read_to_string(&disk_path).unwrap();
        let uri = Url::from_file_path(&disk_path).unwrap();
        client.notify(
            "textDocument/didOpen",
            &json!({"textDocument": {"uri": uri, "languageId": "yaml", "version": 1, "text": source}}),
        );
        let published = loop {
            let message = client.recv();
            if message["method"] == "textDocument/publishDiagnostics"
                && message["params"]["uri"] == uri.as_str()
            {
                break message["params"]["diagnostics"].clone();
            }
        };
        assert_eq!(file["diagnostics"], published, "{rel}");
        for diagnostic in file["diagnostics"].as_array_mut().unwrap() {
            if let Some(uris) = diagnostic
                .get_mut("data")
                .and_then(|data| data.get_mut("schemaUri"))
                .and_then(Value::as_array_mut)
            {
                for schema_uri in uris {
                    if let Some(s) = schema_uri.as_str()
                        && let Some(rest) = normalize_file_uri(s).strip_prefix(&root_prefix)
                    {
                        *schema_uri = json!(format!("file://[ROOT]/{rest}"));
                    }
                }
            }
        }
    }
    client.shutdown();
    client.exit();
    assert_eq!(client.wait_exit().code, Some(0));

    insta::assert_json_snapshot!(report);
}

#[test]
fn sarif_output_validates_against_schema_and_matches_snapshot() {
    let project = Project::new("sarif-snapshot");
    setup_machine_output_fixture(&project);

    let output = project.input(&["--format", "sarif", "."]);
    let raw = stdout(&output, 1);
    assert_valid_sarif(raw);

    let mut sarif: Value = serde_json::from_str(raw).unwrap();
    let expected_root = Url::from_directory_path(&project.0).unwrap();
    assert_eq!(
        normalize_file_uri(
            sarif["runs"][0]["originalUriBaseIds"]["%SRCROOT%"]["uri"]
                .as_str()
                .unwrap()
        ),
        normalize_file_uri(expected_root.as_str())
    );
    sarif["runs"][0]["originalUriBaseIds"]["%SRCROOT%"]["uri"] = json!("[SRCROOT_URI]");
    // The tool version changes every release; assert it, then keep it out of the snapshot.
    assert_eq!(
        sarif["runs"][0]["tool"]["driver"]["version"],
        json!(env!("CARGO_PKG_VERSION"))
    );
    sarif["runs"][0]["tool"]["driver"]["version"] = json!("[VERSION]");
    insta::assert_json_snapshot!(sarif);
}

#[test]
fn sarif_output_is_valid_when_no_diagnostics_are_found() {
    let project = Project::new("sarif-clean");
    project.write(".oxyaml.toml", OFFLINE);
    project.write("valid.yaml", "ok: true\n");

    let output = project.input(&["--format", "sarif", "valid.yaml"]);
    let raw = stdout(&output, 0);
    assert_valid_sarif(raw);

    let sarif: Value = serde_json::from_str(raw).unwrap();
    assert_eq!(sarif["runs"][0]["results"], json!([]));
}

#[test]
fn sarif_output_uses_absolute_uri_for_file_outside_root() {
    let project = Project::new("sarif-outside-root");
    project.write("rules/deployment.json", DEPLOYMENT_SCHEMA);
    project.write(
        "rules/ci.toml",
        &format!(
            "[yaml]\n{OFFLINE}\n[yaml.schemas]\n\"deployment.json\" = \"/deployment.input\"\n"
        ),
    );
    project.write(
        "deployment.input",
        "kind: Deployment\nspec: {replicas: bad}\n",
    );

    let output = project.input(&[
        "--format",
        "sarif",
        "--config",
        "rules/ci.toml",
        "deployment.input",
    ]);
    let raw = stdout(&output, 1);
    assert_valid_sarif(raw);

    let sarif: Value = serde_json::from_str(raw).unwrap();
    let location =
        &sarif["runs"][0]["results"][0]["locations"][0]["physicalLocation"]["artifactLocation"];
    let expected_uri = Url::from_file_path(project.0.join("deployment.input")).unwrap();
    assert_eq!(
        normalize_file_uri(location["uri"].as_str().unwrap()),
        normalize_file_uri(expected_uri.as_str())
    );
    assert!(location.get("uriBaseId").is_none());
}

#[test]
fn local_crd_files_and_kubectl_list_validate_manifests_offline() {
    let project = Project::new("local-crds");
    project.write(
        "crds/certificate.yaml",
        r"apiVersion: apiextensions.k8s.io/v1
kind: CustomResourceDefinition
metadata:
  name: certificates.cert-manager.io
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
                duration:
                  type: string
",
    );
    project.write(
        "crds/list.yaml",
        r"apiVersion: v1
kind: List
items:
  - apiVersion: apiextensions.k8s.io/v1
    kind: CustomResourceDefinition
    metadata:
      name: widgets.example.io
    spec:
      group: example.io
      names:
        kind: Widget
      versions:
        - name: v1
          schema:
            openAPIV3Schema:
              type: object
              properties:
                spec:
                  type: object
                  properties:
                    replicas:
                      type: integer
",
    );
    project.write("crds/broken.yaml", "spec: [\n");
    project.write(
        ".oxyaml.toml",
        &format!(
            "{OFFLINE}kubernetesCRDs = [\"crds/*.yaml\"]\n[schemas]\nkubernetes = \"manifests/*.yaml\"\n"
        ),
    );
    project.write(
        "manifests/cert.yaml",
        r"apiVersion: cert-manager.io/v1
kind: Certificate
metadata:
  name: web-tls
spec:
  secretName: 123
  bogusField: true
",
    );
    project.write(
        "manifests/widget.yaml",
        r#"apiVersion: example.io/v1
kind: Widget
spec:
  replicas: "many"
"#,
    );

    let output = project.input(&["--format", "json", "manifests"]);
    let raw = stdout(&output, 1);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("broken.yaml"), "{stderr}");

    let report: Value = serde_json::from_str(raw).unwrap();
    let files = report.as_array().unwrap();
    assert_eq!(files.len(), 2, "{report}");

    let cert_diags = &files[0]["diagnostics"];
    let cert_messages: Vec<&str> = cert_diags
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["message"].as_str().unwrap())
        .collect();
    assert!(
        cert_messages
            .iter()
            .any(|m| m.contains("Expected \"string\"")),
        "{cert_diags}"
    );
    assert!(
        cert_messages
            .iter()
            .any(|m| m.contains("Property bogusField is not allowed")),
        "{cert_diags}"
    );
    let expected_cert_uri = format!(
        "{}?crd=cert-manager.io/v1/Certificate",
        normalize_file_uri(
            Url::from_file_path(project.0.join("crds/certificate.yaml"))
                .unwrap()
                .as_str()
        )
    );
    let actual_cert_uri = cert_diags[0]["data"]["schemaUri"][0].as_str().unwrap();
    let actual_cert_uri = if cfg!(windows) {
        actual_cert_uri.to_ascii_lowercase()
    } else {
        actual_cert_uri.to_owned()
    };
    assert_eq!(
        actual_cert_uri,
        if cfg!(windows) {
            expected_cert_uri.to_ascii_lowercase()
        } else {
            expected_cert_uri
        }
    );

    let widget_diags = &files[1]["diagnostics"];
    assert_eq!(
        widget_diags[0]["message"],
        "Incorrect type. Expected \"integer\"."
    );
    let expected_list_uri = format!(
        "{}?crd=example.io/v1/Widget",
        normalize_file_uri(
            Url::from_file_path(project.0.join("crds/list.yaml"))
                .unwrap()
                .as_str()
        )
    );
    let actual_list_uri = widget_diags[0]["data"]["schemaUri"][0].as_str().unwrap();
    let actual_list_uri = if cfg!(windows) {
        actual_list_uri.to_ascii_lowercase()
    } else {
        actual_list_uri.to_owned()
    };
    assert_eq!(
        actual_list_uri,
        if cfg!(windows) {
            expected_list_uri.to_ascii_lowercase()
        } else {
            expected_list_uri
        }
    );
}
