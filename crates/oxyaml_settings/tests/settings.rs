use oxyaml_settings::{Sections, Settings};
use serde_json::json;

fn strict_after(http: &serde_json::Value) -> bool {
    let mut settings = Settings::default();
    settings.apply(&Sections::from_keyed(&json!({ "http": *http })));
    settings.http.proxy_strict_ssl
}

#[test]
fn proxy_strict_ssl_defaults_to_verification() {
    assert!(Settings::default().http.proxy_strict_ssl);
    assert!(strict_after(&json!({"proxy": ""})));
    assert!(!strict_after(&json!({"proxyStrictSSL": false})));
}
