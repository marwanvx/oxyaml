//! Re-validation when remote schemas, catalogs, or watched local schema files arrive/change
//! (spec: schema-loading). Expected diagnostics were captured from yls 2.0.0.

mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::http::{HttpServer, reply};
use common::{Client, QUIET, configuration_capabilities};
use serde_json::{Value, json};
use url::Url;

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

fn open_with_schema(client: &mut Client, uri: &str, schema: &str) {
    open(
        client,
        uri,
        &format!("# yaml-language-server: $schema={schema}\na: 1\n"),
    );
}

fn recv_diagnostics(client: &Client, count: usize) -> HashMap<String, Value> {
    let mut by_uri = HashMap::new();
    for _ in 0..count {
        let message = client.recv();
        assert_eq!(
            message["method"], "textDocument/publishDiagnostics",
            "expected publishDiagnostics, got {message}"
        );
        let uri = message["params"]["uri"]
            .as_str()
            .expect("diagnostic uri")
            .to_owned();
        let prev = by_uri.insert(uri.clone(), message["params"]["diagnostics"].clone());
        assert!(prev.is_none(), "duplicate publishDiagnostics for {uri}");
    }
    by_uri
}

fn type_error(url: &str, title: &str, kind: &str) -> Value {
    json!({
        "range": {"start": {"line": 0, "character": 3}, "end": {"line": 0, "character": 4}},
        "message": format!("Incorrect type. Expected \"{kind}\"."),
        "severity": 1,
        "code": 0,
        "source": format!("yaml-schema: {title}"),
        "data": {"schemaUri": [url]}
    })
}

fn file_uri(path: &Path) -> String {
    let uri = Url::from_file_path(path)
        .expect("absolute path")
        .to_string();
    // Match `SchemaId::new` / yls `normalizeId`: lowercase Windows drive letters (`file:///c:/...`).
    match uri.strip_prefix("file:///") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => {
            format!("file:///{}{}", rest[..1].to_ascii_lowercase(), &rest[1..])
        }
        _ => uri,
    }
}

fn fs_path(path: &Path) -> String {
    let path = path.to_string_lossy().into_owned();
    if cfg!(windows) {
        format!("{}{}", path[..1].to_ascii_lowercase(), &path[1..])
    } else {
        path
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("oxyaml-loading-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn uri(&self, name: &str) -> String {
        file_uri(&self.path(name))
    }

    fn write(&self, name: &str, content: &str) -> String {
        let path = self.path(name);
        std::fs::write(&path, content).expect("write fixture file");
        file_uri(&path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn remote_schema_arrival_validates_waiting_documents_without_blocking_others() {
    let http = HttpServer::bind();
    let slow_url = http.url("/slow.json");
    let mut client = Client::spawn_started(&configuration_capabilities());
    answer_settings(
        &mut client,
        &json!({"schemaStore": {"enable": false}, "schemas": {slow_url.clone(): ["slow*.yaml"]}}),
    );

    let slow1 = "file:///work/slow1.yaml";
    let slow2 = "file:///work/slow2.yaml";
    open(&mut client, slow1, "a: 1\n");
    let pending = http.request("/slow.json");
    // Second document sharing the same remote schema does not start a second request.
    open(&mut client, slow2, "a: 1\n");

    // Unrelated local work and requests keep running while the remote schema is pending.
    let other = "file:///work/other.yaml";
    open(&mut client, other, "a: [\n");
    let other_msg = client.recv();
    assert_eq!(other_msg["method"], "textDocument/publishDiagnostics");
    assert_eq!(other_msg["params"]["uri"], other);
    assert_eq!(
        other_msg["params"]["diagnostics"].as_array().map(Vec::len),
        Some(1)
    );

    let symbols = client.request(
        "textDocument/documentSymbol",
        &json!({"textDocument": {"uri": slow1}}),
    );
    assert!(symbols["result"].is_array());

    // Neither slow document publishes prematurely, and no second HTTP request arrives.
    assert!(http.accept(QUIET).is_none());
    assert!(client.recv_within(QUIET).is_none());

    reply(
        pending,
        r#"{"title":"Slow","type":"object","properties":{"a":{"type":"string"}}}"#,
    );

    let published = recv_diagnostics(&client, 2);
    let expected = json!([type_error(&slow_url, "Slow", "string")]);
    assert_eq!(published.get(slow1), Some(&expected));
    assert_eq!(published.get(slow2), Some(&expected));
    // `other.yaml` is not re-published and neither slow document publishes twice.
    assert!(client.recv_within(QUIET).is_none());
}

#[test]
fn schema_requests_leave_workers_free_and_do_not_hold_exit() {
    let http = HttpServer::bind();
    let slow_url = http.url("/slow.json");
    let mut client = Client::spawn_started(&json!({
        "workspace": {"configuration": true},
        "textDocument": {"diagnostic": {}}
    }));
    answer_settings(
        &mut client,
        &json!({"schemaStore": {"enable": false}, "kubernetesCRDStore": {"enable": false}}),
    );
    let slow = "file:///work/slow.yaml";
    open_with_schema(&mut client, slow, &slow_url);
    let other = "file:///work/other.yaml";
    open(&mut client, other, "b: 2");
    let methods = [
        "textDocument/diagnostic",
        "textDocument/hover",
        "textDocument/completion",
        "textDocument/codeLens",
    ];
    for (id, method) in (100..112).zip(methods.into_iter().cycle()) {
        client.send(&json!({
            "jsonrpc": "2.0", "id": id, "method": method,
            "params": {"textDocument": {"uri": slow}, "position": {"line": 1, "character": 0}}
        }));
    }
    let pending = http.request("/slow.json");
    client.send(&json!({
        "jsonrpc": "2.0", "id": 200, "method": "textDocument/documentSymbol",
        "params": {"textDocument": {"uri": other}}
    }));
    let response = client
        .recv_within(Duration::from_secs(3))
        .expect("documentSymbol answers while schema-dependent requests are waiting");
    assert_eq!(response["id"], 200);
    assert!(response["result"].is_array());

    client.notify("$/cancelRequest", &json!({"id": 100}));
    let cancelled = client.recv();
    assert_eq!(cancelled["id"], 100);
    assert_eq!(cancelled["error"]["code"], -32800);

    reply(
        pending,
        r#"{"title":"Slow","type":"object","properties":{"a":{"type":"string","description":"Example field"}}}"#,
    );
    let mut results = HashMap::new();
    for _ in 101..112 {
        let response = client.recv();
        let id = response["id"].as_i64().expect("request id");
        assert!(response.get("result").is_some(), "{response}");
        assert!(id != 100 && results.insert(id, response["result"].clone()).is_none());
    }
    assert_eq!(
        results[&104]["items"][0]["message"],
        "Incorrect type. Expected \"string\"."
    );
    assert!(
        results[&101]["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("Example field")
    );
    assert!(results[&102]["items"].is_array());
    assert!(
        results[&103][0]["command"]["title"]
            .as_str()
            .unwrap()
            .contains("Slow")
    );

    open_with_schema(&mut client, slow, &http.url("/failed.json"));
    client.send(&json!({
        "jsonrpc": "2.0", "id": 201, "method": "textDocument/diagnostic",
        "params": {"textDocument": {"uri": slow}}
    }));
    reply(http.request("/failed.json"), "");
    let failure = client.recv();
    assert_eq!(failure["id"], 201);
    assert!(
        failure["result"]["items"][0]["message"]
            .as_str()
            .unwrap()
            .contains("No content")
    );

    open_with_schema(&mut client, slow, &http.url("/never.json"));
    client.send(&json!({
        "jsonrpc": "2.0", "id": 202, "method": "textDocument/diagnostic",
        "params": {"textDocument": {"uri": slow}}
    }));
    let never = http.request("/never.json");
    let start = Instant::now();
    client.shutdown();
    client.exit();
    assert_eq!(client.wait_exit().code, Some(0));
    assert!(start.elapsed() < Duration::from_secs(3));
    drop(never);
}

#[test]
fn closing_before_schema_arrival_keeps_diagnostics_cleared() {
    let http = HttpServer::bind();
    let mut client = Client::spawn_started(&configuration_capabilities());
    let url = http.url("/close.json");
    answer_settings(
        &mut client,
        &json!({"schemaStore": {"enable": false}, "schemas": {url: ["slow.yaml"]}}),
    );
    let slow = "file:///work/slow.yaml";
    open(&mut client, slow, "a: 1\n");
    let pending = http.request("/close.json");
    client.notify(
        "textDocument/didClose",
        &json!({"textDocument": {"uri": slow}}),
    );
    assert_eq!(recv_diagnostics(&client, 1)[slow], json!([]));
    reply(
        pending,
        r#"{"type":"object","properties":{"a":{"type":"string"}}}"#,
    );
    assert!(client.recv_within(QUIET).is_none());
}

#[test]
fn catalog_arrival_revalidates_open_documents() {
    let http = HttpServer::bind();
    let mut client = Client::spawn_started(&configuration_capabilities());
    answer_settings(
        &mut client,
        &json!({"schemaStore": {"enable": true, "url": http.url("/catalog.json")}}),
    );
    let catalog_req = http.request("/catalog.json");

    let workflow_doc = "file:///work/.github/workflows/ci.yml";
    let other_doc = "file:///work/other.yaml";
    open(&mut client, workflow_doc, "n: 1\n");
    open(&mut client, other_doc, "x: 1\n");
    let initial = recv_diagnostics(&client, 2);
    assert_eq!(initial.get(workflow_doc), Some(&json!([])));
    assert_eq!(initial.get(other_doc), Some(&json!([])));

    let wf_url = http.url("/wf.json");
    reply(
        catalog_req,
        &json!({"schemas": [{"name": "WF", "url": wf_url, "fileMatch": [".github/workflows/*.yml"]}]}).to_string(),
    );

    let wf_req = http.request("/wf.json");
    let other_reval = client.recv();
    assert_eq!(other_reval["method"], "textDocument/publishDiagnostics");
    assert_eq!(other_reval["params"]["uri"], other_doc);
    assert_eq!(other_reval["params"]["diagnostics"], json!([]));

    reply(
        wf_req,
        r#"{"title":"WF","type":"object","properties":{"n":{"type":"string"}}}"#,
    );
    let wf_reval = client.recv();
    assert_eq!(wf_reval["method"], "textDocument/publishDiagnostics");
    assert_eq!(wf_reval["params"]["uri"], workflow_doc);
    assert_eq!(
        wf_reval["params"]["diagnostics"],
        json!([type_error(&wf_url, "WF", "string")])
    );
    assert!(client.recv_within(QUIET).is_none());
}

#[test]
fn crd_schema_arrival_does_not_block_other_documents() {
    let http = HttpServer::bind();
    let mut client = Client::spawn_started(&configuration_capabilities());
    let k8s_schema = json!({"type": "object", "properties": {"kind": {"type": "string"}}});
    client.notify(
        "json/schemaAssociations",
        &json!([[{"uri": "kubernetes", "schema": k8s_schema}]]),
    );
    let yaml = json!({
        "schemaStore": {"enable": false},
        "schemas": {"kubernetes": ["k8s/**"]},
        "kubernetesCRDStore": {"enable": true, "url": http.url("/crds")},
    });
    answer_settings(&mut client, &yaml);
    answer_settings(&mut client, &yaml);

    let k8s_doc = "file:///work/k8s/r.yaml";
    open(
        &mut client,
        k8s_doc,
        "apiVersion: cert-manager.io/v1\nkind: Certificate\nn: 1\n",
    );
    let crd_path = "/crds/cert-manager.io/certificate_v1.json";
    let crd_req = http.request(crd_path);

    let other_doc = "file:///work/other.yaml";
    open(&mut client, other_doc, "a: [\n");
    let other_msg = client.recv();
    assert_eq!(other_msg["method"], "textDocument/publishDiagnostics");
    assert_eq!(other_msg["params"]["uri"], other_doc);

    reply(
        crd_req,
        r#"{"title":"Certificate CRD","properties":{"n":{"type":"string"}}}"#,
    );
    let k8s_msg = client.recv();
    assert_eq!(k8s_msg["method"], "textDocument/publishDiagnostics");
    assert_eq!(k8s_msg["params"]["uri"], k8s_doc);
    assert_eq!(
        k8s_msg["params"]["diagnostics"],
        json!([{
            "range": {"start": {"line": 2, "character": 3}, "end": {"line": 2, "character": 4}},
            "message": "Incorrect type. Expected \"string\".",
            "severity": 1,
            "code": 0,
            "source": "yaml-schema: Certificate CRD",
            "data": {"schemaUri": [http.url(crd_path)]}
        }])
    );
    assert!(client.recv_within(QUIET).is_none());
}

#[test]
fn watched_schema_changes_revalidate_only_when_used_and_cover_transitive_refs() {
    let ws = TempDir::new("watched");
    let sub_uri = ws.write("sub.json", r#"{"type":"string"}"#);
    let s1_uri = ws.write(
        "s1.json",
        r#"{"title":"S1","type":"object","properties":{"a":{"$ref":"./sub.json"}}}"#,
    );
    let s2_uri = ws.write(
        "s2.json",
        r#"{"title":"S2","type":"object","properties":{"b":{"type":"number"}}}"#,
    );
    let unused_uri = ws.write("unused.json", r#"{"title":"Unused","type":"object"}"#);
    let missing_uri = ws.uri("missing.json");

    let mut client = Client::spawn_started(&json!({
        "workspace": {
            "configuration": true,
            "workspaceFolders": true,
            "didChangeWatchedFiles": {"dynamicRegistration": true}
        }
    }));
    answer_settings(
        &mut client,
        &json!({
            "schemaStore": {"enable": false},
            "schemas": {
                s1_uri.clone(): ["doc1.yaml"],
                s2_uri.clone(): ["doc2.yaml"],
                unused_uri.clone(): ["unused.yaml"],
                missing_uri.clone(): ["doc_missing.yaml"],
            }
        }),
    );

    let doc1 = ws.uri("doc1.yaml");
    let doc2 = ws.uri("doc2.yaml");
    let doc3 = ws.uri("doc3.yaml");
    let doc_missing = ws.uri("doc_missing.yaml");

    open(&mut client, &doc1, "a: 1\n");
    open(&mut client, &doc2, "b: x\n");
    open(&mut client, &doc3, "c: 1\n");
    open(&mut client, &doc_missing, "m: 1\n");

    let initial = recv_diagnostics(&client, 4);
    assert_eq!(
        initial.get(&doc1),
        Some(&json!([type_error(&s1_uri, "S1", "string")]))
    );
    assert_eq!(
        initial.get(&doc2),
        Some(&json!([type_error(&s2_uri, "S2", "number")]))
    );
    assert_eq!(initial.get(&doc3), Some(&json!([])));
    assert_eq!(
        initial[&doc_missing][0]["message"],
        format!(
            "Unable to load schema from '{}': No content.",
            fs_path(&ws.path("missing.json"))
        )
    );

    // An unrelated file change does not re-validate anything.
    client.notify(
        "workspace/didChangeWatchedFiles",
        &json!({"changes": [{"uri": ws.uri("other.txt"), "type": 2}]}),
    );
    assert!(client.recv_within(QUIET).is_none());

    // A schema that is configured but not yet loaded by any open document does not re-validate.
    client.notify(
        "workspace/didChangeWatchedFiles",
        &json!({"changes": [{"uri": unused_uri, "type": 2}]}),
    );
    assert!(client.recv_within(QUIET).is_none());

    // Changing a transitive `$ref` file clears the dependent schema and re-validates open documents once each.
    ws.write("sub.json", r#"{"type":"integer"}"#);
    client.notify(
        "workspace/didChangeWatchedFiles",
        &json!({"changes": [{"uri": sub_uri, "type": 2}]}),
    );
    let after_sub = recv_diagnostics(&client, 4);
    assert_eq!(after_sub.get(&doc1), Some(&json!([])));
    assert_eq!(
        after_sub.get(&doc2),
        Some(&json!([type_error(&s2_uri, "S2", "number")]))
    );
    assert_eq!(after_sub.get(&doc3), Some(&json!([])));
    assert!(client.recv_within(QUIET).is_none());

    // Creating a previously missing schema file and notifying `didChangeWatchedFiles` re-validates with it.
    ws.write(
        "missing.json",
        r#"{"title":"Created","type":"object","properties":{"m":{"type":"string"}}}"#,
    );
    client.notify(
        "workspace/didChangeWatchedFiles",
        &json!({"changes": [{"uri": missing_uri.clone(), "type": 1}]}),
    );
    let after_create = recv_diagnostics(&client, 4);
    assert_eq!(
        after_create.get(&doc_missing),
        Some(&json!([type_error(&missing_uri, "Created", "string")]))
    );
    assert!(client.recv_within(QUIET).is_none());
}
