//! External schema registrations supplied by the catalog or by the client.

use std::sync::Arc;

use oxyaml_settings::Settings;
use serde_json::{Map, Value};

use crate::association::{Priority, Registration, Source};
use crate::glob::FilePatternAssociation;
use crate::http::Http;
use crate::paths::{SchemaUri, Workspace, configured_schema_uri};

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
        let schemas = &catalog["schemas"];
        let entries = schemas
            .as_array()
            .into_iter()
            .flatten()
            .chain(schemas.as_object().into_iter().flat_map(Map::values));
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
            let mut file_match = string_array(patterns)?;
            file_match.retain(|pattern| !is_json_pattern(pattern));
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
                    uri: SchemaUri::new(uri),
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
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ClientAssociation {
    pub registration: Registration,
    pub schema: Option<Value>,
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
                uri: configured_schema_uri(
                    workspace,
                    uri,
                    settings.kubernetes_version.as_deref(),
                    Source::Client,
                ),
                file_match: match globs {
                    Value::Array(patterns) => string_array(patterns).unwrap_or_default(),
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

fn string_array(values: &[Value]) -> Option<Vec<String>> {
    values
        .iter()
        .map(|value| value.as_str().map(str::to_owned))
        .collect()
}

fn is_json_pattern(pattern: &str) -> bool {
    let basename = pattern
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("");
    basename
        .rsplit_once('.')
        .is_some_and(|(stem, ext)| !stem.is_empty() && matches!(ext, "json" | "jsonc" | "json5"))
}
