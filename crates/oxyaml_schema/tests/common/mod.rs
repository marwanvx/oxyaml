//! Test loaders: an in-memory map, and the offline `SchemaStore` mapping shared with tools/corpus/dump-schema-resolution.mjs.
#![allow(dead_code)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use oxyaml_schema::{LoadError, SchemaId, SchemaLoader};
use url::Url;

#[derive(Default)]
pub struct MemLoader(pub HashMap<String, String>);

impl MemLoader {
    pub fn with(mut self, url: &str, text: &str) -> Self {
        self.0
            .insert(SchemaId::new(url).to_string(), text.to_owned());
        self
    }
}

impl SchemaLoader for MemLoader {
    fn load(&self, id: &SchemaId) -> Result<String, LoadError> {
        self.0
            .get(id.as_str())
            .cloned()
            .ok_or_else(|| LoadError::new("no offline copy"))
    }
}

pub fn tools_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools")
}

pub fn schemastore_dir() -> PathBuf {
    tools_dir().join("corpus/data/schemastore/src/schemas/json")
}

/// `https://json.schemastore.org/<x>[.json]` from the corpus directory, the JSON meta-schemas from the oracle's AJV.
pub struct OfflineLoader {
    pub schemas: PathBuf,
    pub oracle_modules: PathBuf,
}

impl OfflineLoader {
    pub fn new() -> Self {
        OfflineLoader {
            schemas: schemastore_dir(),
            oracle_modules: tools_dir().join("oracle/node_modules"),
        }
    }

    pub fn available(&self) -> bool {
        self.schemas.is_dir() && self.oracle_modules.join("ajv/dist/refs").is_dir()
    }

    fn local_file(&self, uri: &str) -> Option<PathBuf> {
        let u = Url::parse(uri).ok()?;
        if !matches!(u.scheme(), "http" | "https") {
            return None;
        }
        let p = oxyaml_syntax::decode_uri_component(u.path()).ok()?;
        let host = u.host_str()?;
        let refs = self.oracle_modules.join("ajv/dist/refs");
        if matches!(
            host,
            "json.schemastore.org" | "www.schemastore.org" | "schemastore.org"
        ) {
            let name = p.strip_prefix('/')?;
            if name.is_empty() || name.contains('/') || name.starts_with('.') {
                return None;
            }
            return [name.to_owned(), format!("{name}.json")]
                .iter()
                .map(|n| self.schemas.join(n))
                .find(|f| f.is_file());
        }
        if host == "json-schema.org" {
            let fixed = match p.as_str() {
                "/draft-07/schema" => Some(refs.join("json-schema-draft-07.json")),
                "/draft-06/schema" => Some(refs.join("json-schema-draft-06.json")),
                "/draft-04/schema" => Some(
                    self.oracle_modules
                        .join("ajv-draft-04/dist/refs/json-schema-draft-04.json"),
                ),
                "/draft/2019-09/schema" => Some(refs.join("json-schema-2019-09/schema.json")),
                "/draft/2020-12/schema" => Some(refs.join("json-schema-2020-12/schema.json")),
                _ => None,
            };
            if fixed.is_some() {
                return fixed;
            }
            for v in ["2019-09", "2020-12"] {
                if let Some(n) = p.strip_prefix(&format!("/draft/{v}/meta/"))
                    && !n.is_empty()
                    && n.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
                {
                    return Some(refs.join(format!("json-schema-{v}/meta/{n}.json")));
                }
            }
        }
        None
    }
}

impl SchemaLoader for OfflineLoader {
    fn load(&self, id: &SchemaId) -> Result<String, LoadError> {
        let f = self
            .local_file(id.as_str())
            .ok_or_else(|| LoadError::new("no offline copy"))?;
        std::fs::read_to_string(f).map_err(|e| LoadError::new(e.to_string()))
    }
}
