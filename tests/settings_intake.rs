//! Settings intake scenarios (server-lifecycle spec, "Settings intake"), against the built binary.
//! `oxyaml/test/settings` returns the server's effective settings; it exists only in test builds.

mod common;

use common::{Client, QUIET, configuration_capabilities};
use serde_json::{Value, json};

fn settings(client: &mut Client) -> Value {
    client.request("oxyaml/test/settings", &json!({}))["result"].clone()
}

fn four_sections() -> Value {
    json!({"items": [
        {"section": "yaml"}, {"section": "http"}, {"section": "[yaml]"}, {"section": "editor"}
    ]})
}

#[test]
fn defaults_apply_before_any_configuration() {
    let mut client = Client::spawn_initialized();
    insta::assert_json_snapshot!(settings(&mut client));
}

#[test]
fn pull_requests_exactly_the_four_sections_after_initialized() {
    let client = Client::spawn_started(&configuration_capabilities());
    let request = client.recv();
    assert_eq!(request["method"], "workspace/configuration");
    assert_eq!(request["params"], four_sections());
}

#[test]
fn pulled_configuration_is_applied() {
    let mut client = Client::spawn_started(&configuration_capabilities());
    let request = client.recv();
    client.respond(
        &request,
        &json!([
            {"validate": false, "customTags": ["!Ref"], "schemas": {"kubernetes": "*.k8s.yaml"}, "schemaStore": {"enable": false}},
            {"proxy": "http://127.0.0.1:9"},
            {"editor.tabSize": 4},
            {"detectIndentation": false}
        ]),
    );
    insta::assert_json_snapshot!(settings(&mut client));
}

#[test]
fn null_sections_keep_the_defaults() {
    let mut client = Client::spawn_started(&configuration_capabilities());
    let request = client.recv();
    client.respond(
        &request,
        &json!([{"schemaStore": {"enable": false}}, null, null, null]),
    );
    client.notify("workspace/didChangeConfiguration", &json!({}));
    let request = client.recv();
    client.respond(&request, &json!([null, null, null, null]));
    let mut defaults = settings(&mut Client::spawn_initialized());
    defaults["schemaStore"]["enable"] = json!(false);
    assert_eq!(settings(&mut client), defaults);
}

#[test]
fn failed_pull_keeps_the_settings_and_the_server_serving() {
    let mut client = Client::spawn_started(&configuration_capabilities());
    let request = client.recv();
    client.respond_error(&request, "no configuration");
    assert_eq!(settings(&mut client)["validate"], true);
}

#[test]
fn did_change_configuration_pulls_again() {
    let mut client = Client::spawn_started(&configuration_capabilities());
    let first = client.recv();
    client.respond(
        &first,
        &json!([{"validate": false, "schemaStore": {"enable": false}}, null, null, null]),
    );
    assert_eq!(settings(&mut client)["validate"], false);

    client.notify("workspace/didChangeConfiguration", &json!({"settings": {}}));
    let second = client.recv();
    assert_eq!(second["method"], "workspace/configuration");
    assert_eq!(second["params"], four_sections());
    assert_ne!(second["id"], first["id"]);
    client.respond(&second, &json!([{"validate": true}, null, null, null]));
    assert_eq!(settings(&mut client)["validate"], true);
}

#[test]
fn registers_for_configuration_changes_like_yls() {
    // yls registers when the client supports configuration and dynamic registration of
    // formatting, and sends an empty registerOptions object.
    let mut client = Client::spawn_started(&json!({
        "workspace": {"configuration": true},
        "textDocument": {"formatting": {"dynamicRegistration": true}}
    }));
    let registration = client.recv();
    assert_eq!(registration["method"], "client/registerCapability");
    let registrations = &registration["params"]["registrations"];
    assert_eq!(
        registrations[0]["method"],
        "workspace/didChangeConfiguration"
    );
    assert_eq!(registrations[0]["registerOptions"], json!({}));
    assert!(registrations[0]["id"].is_string());
    client.respond(&registration, &Value::Null);
    assert_eq!(client.recv()["method"], "workspace/configuration");
}

#[test]
fn push_only_client_gets_no_request_and_uses_pushed_settings() {
    let mut client = Client::spawn_started(&json!({}));
    assert_eq!(client.recv_within(QUIET), None);

    client.notify(
        "workspace/didChangeConfiguration",
        &json!({"settings": {"yaml": {"validate": false, "hover": false, "schemaStore": {"enable": false}}, "http": {"proxy": "p"}}}),
    );
    let pushed = settings(&mut client);
    assert_eq!(pushed["validate"], false);
    assert_eq!(pushed["hover"], false);
    assert_eq!(pushed["http"]["proxy"], "p");
}

#[test]
fn a_pulling_client_ignores_pushed_values_and_pulls() {
    let mut client = Client::spawn_started(&configuration_capabilities());
    let first = client.recv();
    client.respond(
        &first,
        &json!([{"schemaStore": {"enable": false}}, null, null, null]),
    );
    client.notify(
        "workspace/didChangeConfiguration",
        &json!({"settings": {"yaml": {"validate": false}}}),
    );
    let pull = client.recv();
    assert_eq!(pull["method"], "workspace/configuration");
    client.respond(&pull, &json!([null, null, null, null]));
    assert_eq!(settings(&mut client)["validate"], true);
}

#[test]
fn initialization_options_provide_the_first_settings() {
    let mut client = Client::spawn(&["--stdio"]);
    client.send(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "processId": null, "rootUri": null, "capabilities": {},
        "initializationOptions": {"yaml": {"completion": false}, "http": {"proxyStrictSSL": true}}
    }}));
    client.recv();
    let applied = settings(&mut client);
    assert_eq!(applied["completion"], false);
    assert_eq!(applied["http"]["proxyStrictSSL"], true);
}
