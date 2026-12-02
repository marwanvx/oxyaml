//! Diagnostics (spec: yaml-syntax-diagnostics), against the built binary. Expected values are what the oracle
//! published for the same text (tools/parity/recorded/diagnostics); each scenario of the spec is a test.

mod common;

use common::{Client, QUIET};
use serde_json::{Value, json};

const URI: &str = "file:///work/a.yaml";
/// tools/corpus/broken/07-duplicate-key.yaml
const DUPLICATE_KEY: &str = include_str!("../../../tools/corpus/broken/07-duplicate-key.yaml");

fn open(client: &mut Client, text: &str, version: i32) {
    client.notify(
        "textDocument/didOpen",
        &json!({"textDocument": {"uri": URI, "languageId": "yaml", "version": version, "text": text}}),
    );
}

fn change(client: &mut Client, text: &str, version: i32) {
    client.notify(
        "textDocument/didChange",
        &json!({"textDocument": {"uri": URI, "version": version}, "contentChanges": [{"text": text}]}),
    );
}

/// The next `publishDiagnostics` for the document.
fn published(client: &Client) -> Value {
    loop {
        let message = client.recv();
        if message["method"] == "textDocument/publishDiagnostics" {
            return message["params"].clone();
        }
    }
}

/// A corpus file and what the oracle published for it.
fn corpus(rel: &str) -> (String, Value) {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools");
    let text = std::fs::read_to_string(format!("{root}/corpus/{rel}")).expect("corpus file");
    let recorded =
        std::fs::read_to_string(format!("{root}/parity/recorded/diagnostics/{rel}.json"))
            .expect("recorded oracle result");
    let recorded: Value = serde_json::from_str(&recorded).expect("recorded json");
    (text, recorded["diagnostics"].clone())
}

/// Diagnostics in a fixed order: the parity harness compares them as a set (tools/parity/normalize.mjs).
fn assert_same_set(actual: &Value, expected: &Value) {
    let (actual, expected) = (
        actual.as_array().expect("an array"),
        expected.as_array().expect("an array"),
    );
    assert_eq!(actual.len(), expected.len(), "{actual:?} vs {expected:?}");
    for item in expected {
        assert!(actual.contains(item), "missing {item}");
    }
}

/// The next request of the server with this method; other messages are skipped.
fn next_request(client: &Client, method: &str) -> Value {
    loop {
        let message = client.recv();
        if message["method"] == method && message.get("id").is_some() {
            return message;
        }
    }
}

/// A client that answers the settings pull with `yaml` and `[yaml]`.
fn configured(capabilities: &Value, yaml: &Value, scoped: &Value) -> Client {
    let mut client = Client::spawn_started(capabilities);
    answer_pull(&mut client, yaml, scoped);
    client
}

fn answer_pull(client: &mut Client, yaml: &Value, scoped: &Value) {
    let request = next_request(client, "workspace/configuration");
    let mut yaml = yaml.clone();
    yaml["schemaStore"] = json!({"enable": false});
    yaml["kubernetesCRDStore"] = json!({"enable": false});
    client.respond(&request, &json!([yaml, {}, scoped, {}]));
}

fn pulling() -> Value {
    json!({"workspace": {"configuration": true}})
}

#[test]
fn bad_indentation() {
    let (text, expected) = corpus("broken/01-bad-indent-mapping.yaml");
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, &text, 1);
    assert_same_set(&published(&client)["diagnostics"], &expected);
}

#[test]
fn second_document_broken() {
    let (text, expected) = corpus("broken/26-error-in-second-document.yaml");
    assert!(expected.as_array().is_some_and(|all| !all.is_empty()));
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, &text, 1);
    let diagnostics = published(&client)["diagnostics"].clone();
    assert_same_set(&diagnostics, &expected);
    // The mistake is on line 11 (zero based 10), in the second document.
    assert!(
        diagnostics
            .as_array()
            .unwrap()
            .iter()
            .all(|d| d["range"]["start"]["line"].as_u64() >= Some(5))
    );
}

#[test]
fn a_broken_file_gets_the_oracles_diagnostic() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, DUPLICATE_KEY, 1);
    assert_eq!(
        published(&client),
        json!({
            "uri": URI,
            "diagnostics": [{
                "code": 0,
                "message": "Map keys must be unique",
                "range": {"start": {"line": 9, "character": 2}, "end": {"line": 9, "character": 9}},
                "severity": 1,
                "source": "YAML"
            }]
        })
    );
}

/// The same error with an emoji (two UTF-16 units, four UTF-8 bytes) or as many ASCII letters before it.
#[test]
fn emoji_before_an_error() {
    for (encoding, emoji_width, letters) in [("utf-16", 2, "ab"), ("utf-8", 4, "abcd")] {
        let capabilities = json!({"general": {"positionEncodings": [encoding]}});
        let mut client = Client::spawn_started(&capabilities);
        assert_eq!(letters.len(), emoji_width);
        open(&mut client, "x: \u{1F600} y: 1\n", 1);
        let with_emoji = published(&client)["diagnostics"].clone();
        change(&mut client, &format!("x: {letters} y: 1\n"), 2);
        let with_letters = published(&client)["diagnostics"].clone();
        assert!(
            with_emoji.as_array().is_some_and(|all| !all.is_empty()),
            "{encoding}"
        );
        assert_eq!(with_emoji, with_letters, "{encoding}");
    }
}

#[test]
fn close_clears_diagnostics() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "a: [\n", 1);
    assert_ne!(published(&client)["diagnostics"], json!([]));
    client.notify(
        "textDocument/didClose",
        &json!({"textDocument": {"uri": URI}}),
    );
    assert_eq!(published(&client), json!({"uri": URI, "diagnostics": []}));
    assert!(client.recv_within(QUIET).is_none());
}

/// Occupies every worker, so the jobs of the two edits wait in the queue: the first is cancelled by the second
/// before any worker looks at it.
#[test]
fn stale_result_dropped() {
    let mut client = Client::spawn_started(&json!({}));
    let blockers: Vec<i64> = (1000..1016).collect();
    for id in &blockers {
        client.send(&json!({"jsonrpc": "2.0", "id": id, "method": "oxyaml/test/block", "params": {"timeoutMs": 20000}}));
    }
    open(&mut client, "a: [\n", 1);
    change(&mut client, "a: 1\n", 2);
    for id in &blockers {
        client.notify("$/cancelRequest", &json!({"id": id}));
    }
    assert_eq!(published(&client), json!({"uri": URI, "diagnostics": []}));
    assert!(
        client
            .recv_within(QUIET)
            .is_none_or(|m| m["method"] != "textDocument/publishDiagnostics")
    );
}

#[test]
fn unused_anchor() {
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "a: &x 1\n", 1);
    let params = published(&client);
    assert_eq!(
        params["diagnostics"],
        json!([{
            "code": 0,
            "message": "Unused anchor \"&x\"",
            "range": {"start": {"line": 0, "character": 3}, "end": {"line": 0, "character": 5}},
            "severity": 3,
            "source": "YAML",
            "tags": [1]
        }])
    );
    change(&mut client, "a: 1\n", 2);
    assert_eq!(published(&client)["diagnostics"], json!([]));
}

#[test]
fn disabled_line() {
    for rel in [
        "yls-tests/yamlValidation-12.yaml",
        "yls-tests/yamlValidation-13.yaml",
    ] {
        let (text, expected) = corpus(rel);
        let mut client = Client::spawn_started(&json!({}));
        open(&mut client, &text, 1);
        assert_eq!(published(&client)["diagnostics"], expected, "{rel}");
        assert_eq!(expected, json!([]));
    }
    // Without the comment the same text has a tab error.
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, "foo:\n\t- bar", 1);
    assert_ne!(published(&client)["diagnostics"], json!([]));
}

#[test]
fn validation_off_at_start() {
    let mut client = configured(&pulling(), &json!({"validate": false}), &json!({}));
    open(&mut client, "a: [\n", 1);
    assert_eq!(published(&client), json!({"uri": URI, "diagnostics": []}));
}

#[test]
fn validation_turned_off() {
    let mut client = configured(&pulling(), &json!({"validate": true}), &json!({}));
    open(&mut client, "a: [\n", 1);
    assert_ne!(published(&client)["diagnostics"], json!([]));
    client.notify("workspace/didChangeConfiguration", &json!({"settings": {}}));
    answer_pull(&mut client, &json!({"validate": false}), &json!({}));
    assert_eq!(published(&client), json!({"uri": URI, "diagnostics": []}));
    // Turned on again, the document is validated again.
    client.notify("workspace/didChangeConfiguration", &json!({"settings": {}}));
    answer_pull(&mut client, &json!({"validate": true}), &json!({}));
    assert_ne!(published(&client)["diagnostics"], json!([]));
}

#[test]
fn scoped_yaml_validate_overrides_the_global_setting() {
    let mut client = configured(
        &pulling(),
        &json!({"validate": true}),
        &json!({"yaml.validate": false}),
    );
    open(&mut client, "a: [\n", 1);
    assert_eq!(published(&client)["diagnostics"], json!([]));
    client.notify("workspace/didChangeConfiguration", &json!({"settings": {}}));
    answer_pull(
        &mut client,
        &json!({"validate": false}),
        &json!({"yaml.validate": true}),
    );
    assert_ne!(published(&client)["diagnostics"], json!([]));
}

#[test]
fn clean_file() {
    let manifest = "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\n  labels:\n    app: web\nspec:\n  replicas: 2\n  template:\n    spec:\n      containers:\n        - name: web\n          image: nginx:1.27\n          ports:\n            - containerPort: 80\n";
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, manifest, 1);
    assert_eq!(published(&client), json!({"uri": URI, "diagnostics": []}));
}

#[test]
fn cloudformation_tag() {
    let mut client = configured(
        &pulling(),
        &json!({"customTags": ["!Ref scalar"]}),
        &json!({}),
    );
    open(&mut client, "Bucket: !Ref MyBucket\n", 1);
    assert_eq!(published(&client)["diagnostics"], json!([]));
}

#[test]
fn unlisted_tag() {
    let (text, expected) = corpus("broken/25-unresolved-tags.yaml");
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, &text, 1);
    let diagnostics = published(&client)["diagnostics"].clone();
    assert_same_set(&diagnostics, &expected);
    assert!(diagnostics.as_array().is_some_and(|all| !all.is_empty()));
    // Listing a tag silences it in the same file.
    let mut client = configured(
        &pulling(),
        &json!({"customTags": ["!GetAtt scalar"]}),
        &json!({}),
    );
    open(&mut client, "a: !GetAtt x.y\n", 1);
    assert_eq!(published(&client)["diagnostics"], json!([]));
}

#[test]
fn garbage_input() {
    // 1 MB of pseudo-random characters, control characters included.
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let text: String = (0..1_000_000)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            char::from_u32((state % 0x80) as u32).unwrap_or(' ')
        })
        .collect();
    let mut client = Client::spawn_started(&json!({}));
    open(&mut client, &text, 1);
    let _ = published(&client);
    assert_eq!(client.shutdown()["result"], Value::Null);
}

#[test]
fn pull_when_supported() {
    let capabilities = json!({
        "textDocument": {"diagnostic": {"dynamicRegistration": true}},
        "workspace": {"configuration": true, "diagnostics": {"refreshSupport": true}}
    });
    let mut client = Client::spawn(&["--stdio"]);
    let result = client.initialize(&capabilities);
    assert_eq!(
        result["capabilities"]["diagnosticProvider"],
        json!({"interFileDependencies": false, "workspaceDiagnostics": false})
    );
    client.notify("initialized", &json!({}));
    answer_pull(&mut client, &json!({}), &json!({}));
    let refresh = next_request(&client, "workspace/diagnostic/refresh");
    client.respond(&refresh, &Value::Null);

    open(&mut client, "a: [\n", 1);
    let report = client.request(
        "textDocument/diagnostic",
        &json!({"textDocument": {"uri": URI}}),
    );
    assert_eq!(report["result"]["kind"], "full");
    assert_eq!(report["result"]["items"][0]["source"], "YAML");
    // Nothing is pushed, not on open, not on change, not on close.
    change(&mut client, "a: 1\n", 2);
    let report = client.request(
        "textDocument/diagnostic",
        &json!({"textDocument": {"uri": URI}}),
    );
    assert_eq!(report["result"], json!({"kind": "full", "items": []}));
    client.notify(
        "textDocument/didClose",
        &json!({"textDocument": {"uri": URI}}),
    );
    assert!(client.recv_within(QUIET).is_none());

    // A settings change asks the client to pull again.
    client.notify("workspace/didChangeConfiguration", &json!({"settings": {}}));
    answer_pull(&mut client, &json!({"validate": false}), &json!({}));
    let _ = next_request(&client, "workspace/diagnostic/refresh");
}

#[test]
fn push_clients_get_no_provider() {
    let mut client = Client::spawn(&["--stdio"]);
    let result = client.initialize(&json!({"textDocument": {"publishDiagnostics": {}}}));
    assert!(result["capabilities"].get("diagnosticProvider").is_none());
}

#[test]
fn style_and_key_ordering_settings() {
    // Default settings allow flow collections and ignore key order.
    let mut client = configured(&pulling(), &json!({}), &json!({}));
    open(&mut client, "b: {d: 1, c: [1, 2]}\na: 1\n", 1);
    assert_eq!(published(&client)["diagnostics"], json!([]));

    // Enabling flowMapping, flowSequence and keyOrdering revalidates with string diagnostic codes.
    client.notify("workspace/didChangeConfiguration", &json!({"settings": {}}));
    answer_pull(
        &mut client,
        &json!({
            "style": {"flowMapping": "forbid", "flowSequence": "forbid"},
            "keyOrdering": true
        }),
        &json!({}),
    );
    assert_eq!(
        published(&client)["diagnostics"],
        json!([
            {
                "range": {"start": {"line": 0, "character": 3}, "end": {"line": 0, "character": 20}},
                "message": "Flow style mapping is forbidden",
                "severity": 1,
                "code": "flowMap",
                "source": "YAML"
            },
            {
                "range": {"start": {"line": 0, "character": 13}, "end": {"line": 0, "character": 19}},
                "message": "Flow style sequence is forbidden",
                "severity": 1,
                "code": "flowSeq",
                "source": "YAML"
            },
            {
                "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}},
                "message": "Wrong ordering of key \"b\" in mapping",
                "severity": 1,
                "code": "mapKeyOrder",
                "source": "YAML"
            },
            {
                "range": {"start": {"line": 0, "character": 4}, "end": {"line": 0, "character": 5}},
                "message": "Wrong ordering of key \"d\" in mapping",
                "severity": 1,
                "code": "mapKeyOrder",
                "source": "YAML"
            }
        ])
    );
}
