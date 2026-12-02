//! External schema registrations supplied by the catalog or by the client.

use std::sync::Arc;

use oxyaml_settings::Settings;
use serde_json::{Map, Value};

use crate::association::{Priority, Registration};
use crate::glob::FilePatternAssociation;
use crate::http::Http;
use crate::paths::{Workspace, check_schema_uri};

/// One entry of the `SchemaStore` catalog.
#[derive(Debug)]
pub struct CatalogEntry {
    pub(crate) registration: Registration,
    pub(crate) globs: Arc<FilePatternAssociation>,
    pub(crate) metadata: Map<String, Value>,
}

impl CatalogEntry {
    /// `getSchemaStoreMatchingSchemas` (settingsHandlers.js).
    #[must_use]
    pub fn fetch(http: &Http, url: &str) -> Option<Vec<Self>> {
        let catalog: Value = serde_json::from_str(&http.fetch(url).ok()?).ok()?;
        let entries: Vec<&Value> = match &catalog["schemas"] {
            Value::Array(entries) => entries.iter().collect(),
            Value::Object(entries) => entries.values().collect(),
            _ => return Some(Vec::new()),
        };
        let mut result = Vec::new();
        for entry in entries {
            let Some(uri) = entry["url"].as_str().filter(|uri| !uri.is_empty()) else {
                continue;
            };
            let patterns = match &entry["fileMatch"] {
                Value::Null => &[][..],
                Value::Array(patterns) => patterns.as_slice(),
                Value::String(patterns) if patterns.is_empty() => &[],
                _ => return None,
            };
            let mut file_match = Vec::new();
            for pattern in patterns {
                let pattern = pattern.as_str()?;
                let basename = pattern
                    .trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .unwrap_or("");
                if !basename.rsplit_once('.').is_some_and(|(stem, ext)| {
                    !stem.is_empty() && matches!(ext, "json" | "jsonc" | "json5")
                }) {
                    file_match.push(pattern.to_owned());
                }
            }
            if file_match.is_empty() && !patterns.is_empty() {
                continue;
            }
            let mut metadata = Map::new();
            for (key, keyword) in [
                ("name", "title"),
                ("description", "description"),
                ("versions", "versions"),
            ] {
                if let Some(value) = entry.get(key).filter(|value| !value.is_null()) {
                    metadata.insert(keyword.to_owned(), value.clone());
                }
            }
            result.push(Self {
                globs: Arc::new(FilePatternAssociation::new(&file_match)),
                registration: Registration {
                    uri: uri.to_owned(),
                    file_match,
                    priority: Priority::STORE,
                },
                metadata,
            });
        }
        Some(result)
    }
}

/// A client-supplied schema registration after URI resolution.
pub struct ClientAssociation {
    pub(crate) registration: Registration,
    pub(crate) schema: Option<Value>,
}

impl ClientAssociation {
    /// Client branch of `updateConfiguration` (settingsHandlers.js).
    #[must_use]
    pub fn registrations(params: &Value, settings: &Settings, workspace: &Workspace) -> Vec<Self> {
        // The typed JSON-RPC notification wraps an array payload in one positional argument.
        let payload = match params.as_array().map(Vec::as_slice) {
            Some([array @ Value::Array(_)]) => array,
            Some([map @ Value::Object(_)]) if !map["uri"].is_string() => map,
            _ => params,
        };
        let make = |uri: &str, globs: &Value, schema: Option<&Value>| Self {
            registration: Registration {
                uri: check_schema_uri(workspace, uri, settings.kubernetes_version.as_deref()),
                file_match: match globs {
                    Value::Array(patterns) => patterns
                        .iter()
                        .map(Value::as_str)
                        .collect::<Option<Vec<_>>>()
                        .unwrap_or_default()
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                    // FilePatternAssociation iterates a string one character at a time.
                    Value::String(patterns) => patterns.chars().map(|c| c.to_string()).collect(),
                    _ => Vec::new(),
                },
                priority: Priority::CLIENT,
            },
            schema: schema.filter(|value| !value.is_null()).cloned(),
        };
        match payload {
            Value::Object(entries) => entries
                .iter()
                .map(|(uri, globs)| make(uri, globs, None))
                .collect(),
            Value::Array(entries) => entries
                .iter()
                .filter_map(|entry| {
                    Some(make(
                        entry["uri"].as_str()?,
                        &entry["fileMatch"],
                        entry.get("schema"),
                    ))
                })
                .collect(),
            _ => Vec::new(),
        }
    }
}
