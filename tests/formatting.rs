//! Whole-document formatting over stdio.

mod common;

use common::{Client, QUIET, configuration_capabilities};
use serde_json::{Value, json};

const URI: &str = "file:///workspace/test.yaml";

fn params(uri: &str, options: &Value) -> Value {
    json!({"textDocument": {"uri": uri}, "options": options})
}

fn open(client: &mut Client, uri: &str, language_id: &str, text: &str) {
    client.notify(
        "textDocument/didOpen",
        &json!({"textDocument": {"uri": uri, "languageId": language_id, "version": 1, "text": text}}),
    );
}

fn changed(client: &mut Client, format: &Value) {
    client.notify(
        "workspace/didChangeConfiguration",
        &json!({"settings": {"yaml": {"validate": false, "schemaStore": {"enable": false}, "format": format}}}),
    );
}

fn formatted(response: &Value) -> Option<&str> {
    let edits = response["result"]
        .as_array()
        .unwrap_or_else(|| panic!("{response}"));
    match edits.as_slice() {
        [] => None,
        [edit] => Some(edit["newText"].as_str().expect("replacement text")),
        _ => panic!("expected at most one edit, got {response}"),
    }
}

fn request(client: &mut Client, options: &Value) -> Value {
    client.request("textDocument/formatting", &params(URI, options))
}

/// Cases from yls's `test/formatter.test.ts`.
#[test]
fn yls_formatter_cases() {
    let mut client = Client::spawn_started(&json!({}));
    let flow = "{\n  key: 'value',\n  food: 'raisins',\n  airport: 'YYZ',\n  lightened_bulb: 'illuminating',\n}\n";
    let prose = "value: aaaa aaaa aaaa aaaa aaaa aaaa aaaa aaaa aaaa aaaa aaaa aaaa aaaa aaaa aaaa aaaa aaaa aaaa aaaa aaaa aaaa aaaa aaaa\n";
    for (name, text, settings, expected) in [
        ("untagged", "cwd: test", json!({}), Some("cwd: test\n")),
        (
            "tagged",
            "cwd:       !Test test",
            json!({}),
            Some("cwd: !Test test\n"),
        ),
        (
            "wrap folded text",
            "comments: >\n                test test test test test test test test test test test test",
            json!({"printWidth": 20, "proseWrap": "always"}),
            Some(
                "comments: >\n  test test test\n  test test test\n  test test test\n  test test test\n",
            ),
        ),
        (
            "keep trailing comma by default",
            flow,
            json!({"singleQuote": true}),
            None,
        ),
        (
            "remove trailing comma",
            flow,
            json!({"singleQuote": true, "trailingComma": false}),
            Some(
                "{\n  key: 'value',\n  food: 'raisins',\n  airport: 'YYZ',\n  lightened_bulb: 'illuminating'\n}\n",
            ),
        ),
        (
            "keep escaped newlines",
            concat!(
                "- name: Example task\n  set_fact:\n    ",
                r#"my_var: "{{ content | regex_replace('\\\\n', '\n') }}""#,
                "\n"
            ),
            json!({}),
            None,
        ),
        (
            "keep floating-point spelling",
            "value: 1.0e+4\n",
            json!({}),
            None,
        ),
        (
            "keep long integer",
            "value: 12345678901234567890\n",
            json!({}),
            None,
        ),
        (
            "never wrap prose",
            prose,
            json!({"proseWrap": "never"}),
            None,
        ),
        (
            "preserve prose",
            prose,
            json!({"proseWrap": "preserve"}),
            None,
        ),
        (
            "keep inline comment",
            "0002-https-from-avdpool-to-server: # Allow HTTPS access from AVD Pool 2 to Qlik server\n  name: 0002-https-from-avdpool-to-server\n  source_addresses:\n    - 1.2.3.4/32\n  protocols:\n    - TCP\n  destination_ports:\n    - \"443\"\n  destination_addresses:\n    - 4.5.6.7/32\n",
            json!({}),
            None,
        ),
        (
            "convert quotes",
            "root:\n  - it: \"should include default selector\"\n",
            json!({"singleQuote": true}),
            Some("root:\n  - it: 'should include default selector'\n"),
        ),
        (
            "remove blank document's newline",
            "\n",
            json!({"singleQuote": true}),
            Some(""),
        ),
        (
            "keep unindented comments separated by blank lines",
            "# Section 1\n\nvariables:\n  - \"C\"\n  - 1\n  - false\n  # four: true\n\n# Section 2\n\nmore_variables:\n  - \"A\"\n  - 2\n",
            json!({}),
            None,
        ),
    ] {
        let mut settings = settings;
        settings["enable"] = json!(true);
        changed(&mut client, &settings);
        open(&mut client, URI, "yaml", text);
        let response = request(&mut client, &json!({"tabSize": 2, "insertSpaces": true}));
        assert_eq!(formatted(&response), expected, "{name}");
    }
}

#[test]
fn preserve_quotes_keeps_scalar_styles_and_is_idempotent() {
    let mut client = Client::spawn_started(&json!({}));
    let options = json!({"tabSize": 2, "insertSpaces": true});
    open(&mut client, URI, "yaml", "key: 'value'\n");
    assert_eq!(
        formatted(&request(&mut client, &options)),
        Some("key: \"value\"\n")
    );

    let cases = [
        (
            "mixed keys and values without a final newline",
            "root:\n    'single key':   \"double value\"\n    \"double key\": 'single value'\n    plain:     plain",
            "root:\n  'single key': \"double value\"\n  \"double key\": 'single value'\n  plain: plain\n",
        ),
        (
            "escapes",
            concat!(
                r#"newline:   "a\nb""#,
                "\n",
                r#"double:    "\"hello\"""#,
                "\n",
                r#"single:    'can''t'"#,
                "\n",
            ),
            concat!(
                r#"newline: "a\nb""#,
                "\n",
                r#"double: "\"hello\"""#,
                "\n",
                r#"single: 'can''t'"#,
                "\n",
            ),
        ),
        (
            "flow collections across documents",
            concat!(
                r#"list:  [ "one" , 'two', plain ]"#,
                "\n---\n",
                r#"map:  {'single': "double", "double": 'single'}"#,
            ),
            concat!(
                r#"list: ["one", 'two', plain]"#,
                "\n---\n",
                r#"map: { 'single': "double", "double": 'single' }"#,
                "\n",
            ),
        ),
    ];
    for single_quote in [false, true] {
        changed(
            &mut client,
            &json!({"enable": true, "singleQuote": single_quote, "preserveQuotes": true}),
        );
        for (name, input, expected) in cases {
            open(&mut client, URI, "yaml", input);
            assert_eq!(
                formatted(&request(&mut client, &options)),
                Some(expected),
                "{name}"
            );
            open(&mut client, URI, "yaml", expected);
            assert_eq!(formatted(&request(&mut client, &options)), None, "{name}");
        }
    }

    changed(
        &mut client,
        &json!({"enable": true, "preserveQuotes": false}),
    );
    open(&mut client, URI, "yaml", "key: 'value'\n");
    assert_eq!(
        formatted(&request(&mut client, &options)),
        Some("key: \"value\"\n")
    );
}

/// Indentation cases from yls's `test/formatter.test.ts`.
#[test]
fn tab_width_falls_back_to_tab_size() {
    let mut client = Client::spawn_started(&json!({}));
    open(
        &mut client,
        URI,
        "yaml",
        "map:\n  k1: v1\n  k2: v2\nlist:\n  - item1\n  - item2\n",
    );
    for options in [
        json!({"tabSize": 5, "insertSpaces": false}),
        json!({"tabWidth": 5, "insertSpaces": true}),
        json!({"tabSize": 3, "tabWidth": 5, "insertSpaces": true}),
        json!({"tabSize": 5, "tabWidth": 0, "insertSpaces": true}),
    ] {
        let response = request(&mut client, &options);
        assert_eq!(
            formatted(&response),
            Some("map:\n     k1: v1\n     k2: v2\nlist:\n     - item1\n     - item2\n")
        );
    }
}

#[test]
fn formats_in_one_edit_to_the_end_in_the_negotiated_encoding() {
    for (encoding, column) in [("utf-16", 12), ("utf-8", 14)] {
        let mut client =
            Client::spawn_started(&json!({"general": {"positionEncodings": [encoding]}}));
        changed(
            &mut client,
            &json!({"enable": true, "bracketSpacing": false}),
        );
        open(&mut client, URI, "yaml", "a: 1\r\n---\r\nb: { x: 🦀 }");
        let response = request(&mut client, &json!({"tabSize": 2, "insertSpaces": true}));
        assert_eq!(
            response["result"],
            json!([{
                "range": {"start": {"line": 0, "character": 0}, "end": {"line": 2, "character": column}},
                "newText": "a: 1\n---\nb: {x: 🦀}\n"
            }])
        );
    }
}

#[test]
fn indentation_over_the_oracle_string_limit_returns_no_edit() {
    let mut client = Client::spawn_started(&json!({}));
    for text in ["root:\n  key: value", "root: { key: [value] }"] {
        open(&mut client, URI, "yaml", text);
        assert_eq!(
            request(
                &mut client,
                &json!({"tabSize": u32::MAX, "insertSpaces": true})
            )["result"],
            json!([])
        );
    }
}

#[test]
fn unopened_invalid_unchanged_and_globally_disabled_return_empty_edits() {
    let mut client = Client::spawn_started(&json!({}));
    let options = json!({"tabSize": 2, "insertSpaces": true});
    assert_eq!(request(&mut client, &options)["result"], json!([]));
    changed(&mut client, &json!({"enable": true}));
    for text in ["bad: [}", "cwd: test\n"] {
        open(&mut client, URI, "yaml", text);
        assert_eq!(request(&mut client, &options)["result"], json!([]));
    }
    open(&mut client, URI, "yaml", "cwd:    test");
    for settings in [json!({"enable": false}), json!({"singleQuote": true})] {
        changed(&mut client, &settings);
        assert_eq!(request(&mut client, &options)["result"], json!([]));
    }
}

fn scoped_request(client: &mut Client, uri: &str, language: &str, result: Option<Value>) -> Value {
    client.send(&json!({
        "jsonrpc": "2.0", "id": 99, "method": "textDocument/formatting",
        "params": params(uri, &json!({"tabSize": 2, "insertSpaces": true}))
    }));
    let pull = client.recv();
    assert_eq!(pull["method"], "workspace/configuration", "{pull}");
    let expected_uri = if cfg!(windows) {
        uri.to_lowercase()
    } else {
        uri.to_owned()
    };
    assert_eq!(
        pull["params"]["items"],
        json!([
            {"scopeUri": expected_uri, "section": "yaml.format"},
            {"scopeUri": expected_uri, "section": format!("[{language}]")}
        ])
    );
    if let Some(result) = result {
        client.respond(&pull, &result);
    } else {
        client.respond_error(&pull, "configuration unavailable");
    }
    let response = client.recv();
    assert_eq!(response["id"], 99, "{response}");
    response
}

/// Scoped configuration cases from yls's `test/formatter.test.ts`.
#[test]
fn resolves_scoped_formatter_and_language_settings_per_document() {
    let mut capabilities = configuration_capabilities();
    capabilities["textDocument"] = json!({"diagnostic": {}});
    let mut client = Client::spawn_started(&capabilities);
    let pull = client.recv();
    client.respond(&pull, &json!([
        {"validate": false, "schemaStore": {"enable": false}, "format": {"enable": true, "singleQuote": false}},
        {}, {}, {}
    ]));
    let single = "file:///workspace/single/test.yaml";
    let double = "file:///workspace/double/test.yaml";
    let text = "root:\n  - child: \"text\"\n";
    open(&mut client, single, "yaml", text);
    open(&mut client, double, "yaml", text);
    let response = scoped_request(
        &mut client,
        single,
        "yaml",
        Some(json!([{"singleQuote": true}, {}])),
    );
    assert_eq!(formatted(&response), Some("root:\n  - child: 'text'\n"));
    let response = scoped_request(
        &mut client,
        double,
        "yaml",
        Some(json!([{"singleQuote": false}, {}])),
    );
    assert_eq!(formatted(&response), None);

    open(&mut client, URI, "ansible", "cwd:    test");
    let response = scoped_request(
        &mut client,
        URI,
        "ansible",
        Some(json!([{}, {"yaml.format.enable": false, "editor.tabSize": 5}])),
    );
    assert_eq!(formatted(&response), None);
    let response = scoped_request(&mut client, URI, "ansible", None);
    assert_eq!(formatted(&response), Some("cwd: test\n"));

    open(&mut client, URI, "ansible", "cwd:\n  test: test");
    let response = scoped_request(
        &mut client,
        URI,
        "ansible",
        Some(json!([{"tabWidth": 3}, {"editor.tabSize": 5}])),
    );
    assert_eq!(formatted(&response), Some("cwd:\n   test: test\n"));

    client.notify("workspace/didChangeConfiguration", &json!({}));
    let pull = client.recv();
    client.respond(
        &pull,
        &json!([
            {"validate": false, "schemaStore": {"enable": false}, "format": {}},
            {}, {}, {}
        ]),
    );
    let response = scoped_request(
        &mut client,
        URI,
        "ansible",
        Some(json!([{}, {"yaml.format.enable": true}])),
    );
    assert_eq!(formatted(&response), None);
}

#[test]
fn preserve_quotes_respects_document_scoped_settings() {
    let mut capabilities = configuration_capabilities();
    capabilities["textDocument"] = json!({"diagnostic": {}});
    let mut client = Client::spawn_started(&capabilities);
    let pull = client.recv();
    client.respond(
        &pull,
        &json!([
            {"validate": false, "schemaStore": {"enable": false}, "format": {"enable": true, "preserveQuotes": true}},
            {}, {}, {}
        ]),
    );
    open(&mut client, URI, "yaml", "key:    'value'\n");
    for (scoped, expected) in [
        (json!({}), "key: 'value'\n"),
        (json!({"preserveQuotes": false}), "key: \"value\"\n"),
        (json!({"preserveQuotes": true}), "key: 'value'\n"),
    ] {
        let response = scoped_request(&mut client, URI, "yaml", Some(json!([scoped, {}])));
        assert_eq!(formatted(&response), Some(expected));
    }
}

#[test]
fn registers_and_unregisters_formatting_after_configuration_changes() {
    let mut client = Client::spawn(&["--stdio"]);
    let capabilities = json!({
        "workspace": {"configuration": true},
        "textDocument": {"formatting": {"dynamicRegistration": true}}
    });
    let result = client.initialize(&capabilities);
    assert_eq!(result["capabilities"]["documentFormattingProvider"], false);
    client.notify("initialized", &json!({}));
    let configure = client.recv();
    assert_eq!(
        configure["params"]["registrations"][0]["method"],
        "workspace/didChangeConfiguration"
    );
    client.respond(&configure, &Value::Null);

    let configure_format =
        |client: &mut Client, format: Value| {
            let pull = client.recv();
            assert_eq!(pull["method"], "workspace/configuration");
            client.respond(&pull, &json!([
            {"validate": false, "schemaStore": {"enable": false}, "format": format}, {}, {}, {}
        ]));
        };
    configure_format(&mut client, json!({"enable": true}));
    let register = client.recv();
    assert_eq!(register["method"], "client/registerCapability");
    let registration = &register["params"]["registrations"][0];
    assert_eq!(registration["method"], "textDocument/formatting");
    assert_eq!(
        registration["registerOptions"]["documentSelector"],
        json!([
            {"language":"yaml"}, {"language":"yaml-textmate"}, {"language":"yaml-tmlanguage"},
            {"language":"ansible"}, {"language":"azure-pipelines"}, {"language":"dockercompose"},
            {"language":"github-actions-workflow"}, {"language":"home-assistant"}, {"language":"manifest-yaml"},
            {"language":"spring-boot-properties-yaml"}
        ])
    );

    client.notify("workspace/didChangeConfiguration", &json!({}));
    configure_format(&mut client, json!({"enable": true, "singleQuote": true}));
    client.notify("workspace/didChangeConfiguration", &json!({}));
    configure_format(&mut client, json!({}));
    assert!(client.recv_within(QUIET).is_none());
    client.respond(&register, &Value::Null);
    let unregister = client.recv();
    assert_eq!(unregister["method"], "client/unregisterCapability");
    assert_eq!(
        unregister["params"]["unregisterations"],
        json!([
            {"id": registration["id"], "method": "textDocument/formatting"}
        ])
    );
    client.respond(&unregister, &Value::Null);

    client.notify("workspace/didChangeConfiguration", &json!({}));
    configure_format(&mut client, json!({"enable": true}));
    let register_again = client.recv();
    assert_eq!(register_again["method"], "client/registerCapability");
    assert_ne!(
        register_again["params"]["registrations"][0]["id"],
        registration["id"]
    );
    client.respond(&register_again, &Value::Null);
}
