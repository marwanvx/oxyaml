//! `schemaRequestHandler` (`services/schemaRequestHandler.js`): the content of a schema URL.

use std::collections::HashMap;
use std::sync::Arc;

use oxyaml_schema::{LoadError, SchemaId, SchemaLoader};
use serde_json::{Map, Value};
use url::Url;

use crate::http::{Http, HttpConfig};
use crate::paths::EMPTY_SCHEMA_URL;
use crate::sources::{CatalogEntry, ClientAssociation};

/// The client as a source of schema content (`vscode/content`).
pub trait ContentClient: Send + Sync {
    /// `yamlSettings.useVSCodeContentRequest`: the client sent `yaml/registerContentRequest`.
    fn registered(&self) -> bool;

    /// Asks the client for the content of `url` and waits for the answer.
    ///
    /// # Errors
    /// The client's error message, or why no answer came.
    fn content(&self, url: &str) -> Result<String, String>;
}

/// Loads `file:` URLs from disk and http(s) URLs through the client when it registered for them, else over HTTP.
/// shortcut: any other scheme (`custom/schema/content`) fails without a reason.
pub struct Loader {
    client: Option<Arc<dyn ContentClient>>,
    http: Arc<Http>,
    inline: HashMap<SchemaId, Value>,
    metadata: HashMap<String, Map<String, Value>>,
}

impl Default for Loader {
    /// No client, no cache directory: tests.
    fn default() -> Self {
        Self::new(None, Arc::new(Http::new(&HttpConfig::default(), None)))
    }
}

impl Loader {
    #[must_use]
    pub fn new(client: Option<Arc<dyn ContentClient>>, http: Arc<Http>) -> Self {
        Self {
            client,
            http,
            inline: HashMap::new(),
            metadata: HashMap::new(),
        }
    }

    /// `registerExternalSchema`: the last inline schema and catalog metadata for each URI win.
    #[must_use]
    pub fn with_registrations(
        mut self,
        client: Vec<ClientAssociation>,
        catalog: &[CatalogEntry],
        previous: Option<&Self>,
    ) -> Self {
        self.inline = client
            .into_iter()
            .filter_map(|entry| Some((SchemaId::new(&entry.registration.uri), entry.schema?)))
            .collect();
        // The oracle keeps metadata when it clears the schema handles and their globs.
        if let Some(previous) = previous {
            self.metadata.clone_from(&previous.metadata);
        }
        self.metadata.extend(
            catalog
                .iter()
                .filter(|entry| !entry.metadata.is_empty())
                .map(|entry| (entry.registration.uri.clone(), entry.metadata.clone())),
        );
        self
    }
}

impl SchemaLoader for Loader {
    fn registered_schema(&self, id: &SchemaId) -> Option<&Value> {
        self.inline.get(id)
    }

    fn metadata(&self, uri: &str) -> Option<&Map<String, Value>> {
        self.metadata.get(uri)
    }

    fn load(&self, id: &SchemaId) -> Result<String, LoadError> {
        let uri = id.as_str();
        let scheme = uri
            .split_once(':')
            .map_or("", |(scheme, _)| scheme)
            .to_ascii_lowercase();
        match scheme.as_str() {
            // a file that cannot be read gives `''`, which yls reports as "No content"
            "file" => Ok(Url::parse(uri)
                .ok()
                .and_then(|url| url.to_file_path().ok())
                .and_then(|path| std::fs::read(path).ok())
                .map_or_else(String::new, |bytes| {
                    String::from_utf8_lossy(&bytes).into_owned()
                })),
            "vscode" if uri == EMPTY_SCHEMA_URL => Ok("true".to_owned()),
            "http" | "https" => match &self.client {
                Some(client) if client.registered() => client.content(uri).map_err(LoadError::new),
                _ => self.http.fetch(uri).map_err(LoadError::new),
            },
            _ => Err(LoadError::new("")),
        }
    }
}
