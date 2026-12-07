//! End-to-end LSP fixtures; expected diagnostics were captured from yls 2.0.0 via `tools/lsp`'s `LspClient`.

mod common;

use common::http::{HttpServer, reply};
use common::{Client, QUIET, configuration_capabilities};
use serde_json::{Value, json};
use url::Url;

const WORKFLOW: &str = "file:///work/.github/workflows/ci.yml";
const WORKFLOW_GLOB: &str = ".github/workflows/*.yml";
const WORKFLOW_SCHEMA: &str = r#"{"title":"Workflow body","properties":{"n":{"type":"string"}}}"#;
const SETTINGS_SCHEMA: &str =
    r#"{"title":"Settings schema","properties":{"n":{"type":"integer"}}}"#;
const KUBERNETES: &str = "https://raw.githubusercontent.com/yannh/kubernetes-json-schema/master/v1.34.1-standalone-strict/all.json";
const KUBERNETES_SCHEMA: &str =
    r#"{"title":"Kubernetes fallback","properties":{"n":{"type":"integer"}}}"#;
const CRD: &str = "/crds/cert-manager.io/certificate_v1.json";
const CRD_SCHEMA: &str = r#"{"title":"Certificate CRD","properties":{"n":{"type":"string"}}}"#;
const KUBERNETES_DOC: &str = "file:///work/k8s/r.yaml";
const SEQUENCE_SCHEMA: &str = r#"{"schemaSequence":[{"title":"First document","type":"object","properties":{"n":{"type":"string"}}}]}"#;

#[test]
fn fixture_server_waits_for_request_bytes_after_accept() {
    let http = HttpServer::bind();
    let address = http
        .url("/")
        .strip_prefix("http://")
        .expect("HTTP fixture URL")
        .trim_end_matches('/')
        .to_owned();
    let client = std::thread::spawn(move || {
        let mut stream = std::net::TcpStream::connect(address).expect("connect fixture client");
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::io::Write::write_all(&mut stream, b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .expect("write fixture request");
    });
    let _request = http.request("/");
    client.join().expect("fixture client finishes");
}

fn answer_settings(client: &mut Client, yaml: &Value) {
    let request = client.recv();
    assert_eq!(request["method"], "workspace/configuration");
    client.respond(&request, &json!([yaml, {}, {}, {}]));
}

fn open(client: &mut Client, uri: &str, text: &str) {
    client.notify(
        "textDocument/didOpen",
        &json!({"textDocument": {"uri": uri, "languageId": "yaml", "version": 1, "text": text}}),
    );
}

fn change(client: &mut Client, uri: &str, text: &str, version: u32) {
    client.notify(
        "textDocument/didChange",
        &json!({"textDocument": {"uri": uri, "version": version}, "contentChanges": [{"text": text}]}),
    );
}

fn diagnostics(message: &Value, uri: &str) -> Value {
    assert_eq!(message["method"], "textDocument/publishDiagnostics");
    assert_eq!(message["params"]["uri"], uri);
    message["params"]["diagnostics"].clone()
}

fn type_error(url: &str, line: u32, end: u32, title: &str, kind: &str) -> Value {
    json!({
        "range": {"start": {"line": line, "character": 3}, "end": {"line": line, "character": end}},
        "message": format!("Incorrect type. Expected \"{kind}\"."),
        "severity": 1,
        "code": 0,
        "source": format!("yaml-schema: {title}"),
        "data": {"schemaUri": [url]}
    })
}

fn catalog(http: &HttpServer) -> String {
    json!({"schemas": [
        {"name": "Workflow catalog", "url": http.url("/workflow.json"),
         "fileMatch": [WORKFLOW_GLOB, "*.json5"]},
        {"name": "JSON only", "url": http.url("/json-only.json"), "fileMatch": ["*.json"]}
    ]})
    .to_string()
}

#[test]
fn schema_store_is_nonblocking_and_settings_beat_the_catalog() {
    let http = HttpServer::bind();
    let mut client = Client::spawn_started(&configuration_capabilities());
    // The catalog is fetched directly even if the client serves the schemas it lists.
    client.notify("yaml/registerContentRequest", &json!({}));
    let store = json!({"enable": true, "url": http.url("/catalog.json")});
    let explicit = http.url("/settings.json");
    answer_settings(
        &mut client,
        &json!({"schemaStore": store, "schemas": {explicit.clone(): [".github/workflows/priority.yml"]}}),
    );
    let pending = http.request("/catalog.json");
    let priority_file = "file:///work/.github/workflows/priority.yml";
    open(&mut client, priority_file, "n: true");
    assert_eq!(diagnostics(&client.recv(), priority_file), json!([]));
    client.notify(
        "textDocument/didClose",
        &json!({"textDocument": {"uri": priority_file}}),
    );
    client.recv();
    open(&mut client, WORKFLOW, "n: 1");
    assert_eq!(diagnostics(&client.recv(), WORKFLOW), json!([]));
    reply(pending, &catalog(&http));

    // Once the catalog arrives, open documents are re-validated automatically.
    let workflow = http.url("/workflow.json");
    let request = client.recv();
    assert_eq!(request["method"], "vscode/content");
    assert_eq!(request["params"], json!([workflow]));
    client.respond(&request, &json!(WORKFLOW_SCHEMA));
    assert_eq!(
        diagnostics(&client.recv(), WORKFLOW),
        json!([type_error(&workflow, 0, 4, "Workflow catalog", "string")])
    );

    // This path matches both the catalog and yaml.schemas; yls chooses the settings schema.
    open(&mut client, priority_file, "n: true");
    let request = client.recv();
    assert_eq!(request["method"], "vscode/content");
    assert_eq!(request["params"], json!([explicit]));
    client.respond(&request, &json!(SETTINGS_SCHEMA));
    assert_eq!(
        diagnostics(&client.recv(), priority_file),
        json!([type_error(&explicit, 0, 7, "Settings schema", "integer")])
    );

    let json_uri = "file:///work/config.json";
    open(&mut client, json_uri, "n: 1");
    assert_eq!(diagnostics(&client.recv(), json_uri), json!([]));
    client.notify(
        "textDocument/didClose",
        &json!({"textDocument": {"uri": json_uri}}),
    );
    client.recv();

    assert!(http.accept(QUIET).is_none());
}

#[test]
fn disabled_schema_store_does_not_fetch_or_associate() {
    let http = HttpServer::bind();
    let mut client = Client::spawn_started(&configuration_capabilities());
    answer_settings(
        &mut client,
        &json!({"schemaStore": {"enable": false, "url": http.url("/catalog.json")}}),
    );
    open(&mut client, WORKFLOW, "n: 1");
    assert_eq!(diagnostics(&client.recv(), WORKFLOW), json!([]));
    assert!(http.accept(QUIET).is_none());
}

fn open_kubernetes_documents(client: &mut Client, crd_catalog: &str) {
    client.notify(
        "json/schemaAssociations",
        &json!([[{"uri": "kubernetes", "schema": serde_json::from_str::<Value>(KUBERNETES_SCHEMA).unwrap()}]]),
    );
    let yaml = json!({
        "schemaStore": {"enable": false},
        "schemas": {"kubernetes": ["k8s/**"]},
        "kubernetesCRDStore": {"enable": true, "url": crd_catalog},
    });
    answer_settings(client, &yaml);
    answer_settings(client, &yaml);
    open(
        client,
        KUBERNETES_DOC,
        "apiVersion: cert-manager.io/v1\nkind: Certificate\nn: 1\n---\napiVersion: v1\nkind: Other\nn: bad",
    );
}

fn assert_crd_diagnostics(client: &Client, crd_url: &str) {
    assert_eq!(
        diagnostics(&client.recv(), KUBERNETES_DOC),
        json!([
            type_error(crd_url, 2, 4, "Certificate CRD", "string"),
            type_error(KUBERNETES, 6, 6, "Kubernetes fallback", "integer"),
        ])
    );
}

#[test]
fn kubernetes_crd_is_selected_per_document() {
    let http = HttpServer::bind();
    let mut client = Client::spawn_started(&configuration_capabilities());
    open_kubernetes_documents(&mut client, &http.url("/crds"));
    reply(http.request(CRD), CRD_SCHEMA);
    assert_crd_diagnostics(&client, &http.url(CRD));
}

#[test]
fn kubernetes_crd_content_can_be_served_by_the_client() {
    let mut client = Client::spawn_started(&configuration_capabilities());
    client.notify("yaml/registerContentRequest", &json!({}));
    open_kubernetes_documents(&mut client, "https://example.test/crds");
    let crd_url = format!("https://example.test{CRD}");
    let request = client.recv();
    assert_eq!(request["method"], "vscode/content");
    assert_eq!(request["params"], json!([crd_url]));
    client.respond(&request, &json!(CRD_SCHEMA));
    assert_crd_diagnostics(&client, &crd_url);
}

#[test]
fn schema_sequence_selects_by_document_index_and_ignores_indices_past_the_end() {
    let mut client = Client::spawn_started(&configuration_capabilities());
    client.notify("yaml/registerContentRequest", &json!({}));
    let yaml = json!({
        "schemaStore": {"enable": false},
        "schemas": {"https://example.test/schema-sequence.json": ["*.yaml"]},
    });
    answer_settings(&mut client, &yaml);

    let uri = "file:///work/sequence.yaml";
    open(&mut client, uri, "n: 1\n---\nn: 2");
    let request = client.recv();
    assert_eq!(request["method"], "vscode/content");
    assert_eq!(
        request["params"],
        json!(["https://example.test/schema-sequence.json"])
    );
    client.respond(&request, &json!(SEQUENCE_SCHEMA));
    assert_eq!(
        diagnostics(&client.recv(), uri),
        json!([{
            "range": {"start": {"line": 0, "character": 3}, "end": {"line": 0, "character": 4}},
            "message": "Incorrect type. Expected \"string\".",
            "severity": 1,
            "code": 0,
            "source": "yaml-schema: First document",
            "data": {"schemaUri": []}
        }])
    );
}

#[test]
fn client_notifications_replace_associations_and_accept_inline_schemas() {
    let mut client = Client::spawn_started(&configuration_capabilities());
    client.notify("yaml/registerContentRequest", &json!({}));
    let yaml = json!({"schemaStore": {"enable": false}});
    answer_settings(&mut client, &yaml);

    let uri = "file:///work/a.foo.yaml";
    let remote = "https://example.test/client.json";
    open(&mut client, uri, "n: 1");
    assert_eq!(diagnostics(&client.recv(), uri), json!([]));
    client.notify("json/schemaAssociations", &json!({remote: ["*.foo.yaml"]}));
    answer_settings(&mut client, &yaml);
    let request = client.recv();
    assert_eq!(request["method"], "vscode/content");
    assert_eq!(request["params"], json!([remote]));
    client.respond(
        &request,
        &json!(r#"{"title":"Client map","properties":{"n":{"type":"string"}}}"#),
    );
    assert_eq!(
        diagnostics(&client.recv(), uri),
        json!([type_error(remote, 0, 4, "Client map", "string")])
    );

    let inline = "https://example.test/inline.json";
    client.notify(
        "json/schemaAssociations",
        &json!([[{"uri": inline, "fileMatch": ["*.foo.yaml"],
                 "schema": {"title": "Client array", "properties": {"n": {"type": "integer"}}}}]]),
    );
    answer_settings(&mut client, &yaml);
    assert_eq!(diagnostics(&client.recv(), uri), json!([]));
    change(&mut client, uri, "n: nope", 2);
    assert_eq!(
        diagnostics(&client.recv(), uri),
        json!([type_error(inline, 0, 7, "Client array", "integer")])
    );
}

#[test]
fn local_crd_wins_over_remote_catalog() {
    let temp = std::env::temp_dir().join(format!("oxyaml-local-crd-lsp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(temp.join("crds")).unwrap();
    let crd_path = temp.join("crds/certificate.yaml");
    std::fs::write(
        &crd_path,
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

    let http = HttpServer::bind();
    let root_uri = Url::from_directory_path(&temp).unwrap();
    let mut client = Client::spawn(&["--stdio"]);
    client.initialize_with(
        &json!({ "rootUri": root_uri }),
        &configuration_capabilities(),
    );
    client.notify("initialized", &json!({}));

    let yaml = json!({
        "schemaStore": {"enable": false},
        "schemas": {"kubernetes": ["k8s/**"]},
        "kubernetesCRDStore": {"enable": true, "url": http.url("/crds")},
        "kubernetesCRDs": ["crds/*.yaml"],
    });
    answer_settings(&mut client, &yaml);

    let doc_uri = format!("{root_uri}k8s/cert.yaml");
    open(
        &mut client,
        &doc_uri,
        "apiVersion: cert-manager.io/v1\nkind: Certificate\nspec:\n  secretName: 123\n",
    );

    let diags = diagnostics(&client.recv(), &doc_uri);
    assert_eq!(diags.as_array().unwrap().len(), 1, "{diags}");
    assert_eq!(diags[0]["message"], "Incorrect type. Expected \"string\".");
    let mut expected_crd_uri = format!(
        "{}?crd=cert-manager.io/v1/Certificate",
        Url::from_file_path(&crd_path).unwrap()
    );
    if cfg!(windows) {
        expected_crd_uri = expected_crd_uri.to_ascii_lowercase();
    }
    let mut actual_crd_uri = diags[0]["data"]["schemaUri"][0]
        .as_str()
        .unwrap()
        .to_owned();
    if cfg!(windows) {
        actual_crd_uri = actual_crd_uri.to_ascii_lowercase();
    }
    assert_eq!(actual_crd_uri, expected_crd_uri);
    // Remote CRD catalog must not be contacted when the local CRD matched.
    assert!(http.accept(QUIET).is_none());

    // Reloading settings picks up new CRD files and warns via window/logMessage on unreadable ones.
    let updated_yaml = json!({
        "schemaStore": {"enable": false},
        "schemas": {"kubernetes": ["k8s/**"]},
        "kubernetesCRDStore": {"enable": false},
        "kubernetesCRDs": ["crds/*.yaml", "crds/missing.yaml"],
    });
    client.notify("workspace/didChangeConfiguration", &json!({}));
    answer_settings(&mut client, &updated_yaml);

    let mut saw_warning = false;
    let mut saw_revalidated = false;
    while !saw_warning || !saw_revalidated {
        let msg = client.recv();
        if msg["method"] == "window/logMessage"
            && msg["params"]["message"]
                .as_str()
                .is_some_and(|text| text.contains("missing.yaml"))
        {
            saw_warning = true;
        } else if msg["method"] == "textDocument/publishDiagnostics"
            && msg["params"]["uri"] == doc_uri
        {
            saw_revalidated = true;
        }
    }

    client.shutdown();
    client.exit();
    let _ = client.wait_exit();
    let _ = std::fs::remove_dir_all(&temp);
}
