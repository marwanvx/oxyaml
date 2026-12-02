//! `schemaRequestHandler` (`services/schemaRequestHandler.js`): the content of a schema URL.

use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use oxyaml_schema::{LoadError, SchemaId, SchemaLoader};
use serde_json::{Map, Value};
use url::Url;

use crate::http::{Http, HttpConfig};
use crate::paths::EMPTY_SCHEMA_URL;
use crate::sources::{CatalogEntry, ClientAssociation};

/// The client's `custom/schema/request` callback, registered by `yaml/registerCustomSchemaRequest`.
pub trait CustomSchemaProvider: Send + Sync {
    /// Whether the client registered this callback.
    fn registered(&self) -> bool;

    /// Asks which schemas apply to `resource`; an empty result is a valid provider response.
    ///
    /// # Errors
    /// The client's error message, or why no answer came.
    fn schemas(&self, resource: &str) -> Result<Vec<String>, String>;
}

/// The client as a source of schema content (`vscode/content`).
pub trait ContentClient: Send + Sync {
    /// `yamlSettings.useVSCodeContentRequest`: the client sent `yaml/registerContentRequest`.
    fn registered(&self) -> bool;

    /// Asks the client for the content of `url` and waits for the answer.
    ///
    /// # Errors
    /// The client's error message, or why no answer came.
    fn content(&self, url: &str) -> Result<String, String>;

    /// Asks the client for a schema with a non-file, non-HTTP scheme (`custom/schema/content`).
    ///
    /// # Errors
    /// The client's error message, or why no answer came.
    fn custom_content(&self, _url: &str) -> Result<String, String> {
        Err(String::new())
    }
}

/// The in-memory schemas changed by `json/schema/modify`.
type SchemaOverrides = Arc<RwLock<HashMap<SchemaId, Value>>>;
type SchemaContentCache = Arc<RwLock<HashMap<SchemaId, String>>>;

/// Loads `file:` URLs from disk, http(s) URLs through the client when registered, and other schemes through the client.
pub struct Loader {
    client: Option<Arc<dyn ContentClient>>,
    http: Arc<Http>,
    inline: HashMap<SchemaId, Value>,
    metadata: HashMap<String, Map<String, Value>>,
    overrides: SchemaOverrides,
    content_cache: SchemaContentCache,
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
            overrides: Arc::default(),
            content_cache: Arc::default(),
        }
    }

    /// `getResolvedSchema`: content from an inline registration, saved modification, or schema request.
    ///
    /// # Errors
    ///
    /// The schema content cannot be loaded or is not valid JSON.
    pub fn schema_value(&self, id: &SchemaId) -> Result<Value, LoadError> {
        if let Some(value) = self.inline.get(id) {
            return Ok(value.clone());
        }
        if let Some(value) = self
            .overrides
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
        {
            return Ok(value.clone());
        }
        let content = self
            .content_cache
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned()
            .map_or_else(|| self.load(id), Ok)?;
        serde_json::from_str(&content)
            .map_err(|error| LoadError::new(format!("schema content is not JSON: {error}")))
    }

    /// `saveSchema`: replace a schema's content and invalidate its resolved form.
    pub fn save_schema(&self, id: SchemaId, content: Value) {
        self.overrides
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, content);
    }

    /// `deleteSchema`: remove saved content so the next load asks its original source again.
    pub fn delete_schema(&self, id: &SchemaId) {
        self.overrides
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
        self.content_cache
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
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
        if let Some(value) = self
            .overrides
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
        {
            return serde_json::to_string(value).map_err(|error| LoadError::new(error.to_string()));
        }
        if let Some(content) = self
            .content_cache
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
        {
            return Ok(content.clone());
        }
        let content = self.load_source(id)?;
        self.content_cache
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id.clone(), content.clone());
        Ok(content)
    }

    fn load_uncached(&self, id: &SchemaId) -> Result<String, LoadError> {
        if let Some(value) = self
            .overrides
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
        {
            return serde_json::to_string(value).map_err(|error| LoadError::new(error.to_string()));
        }
        self.load_source(id)
    }
}

impl Loader {
    fn load_source(&self, id: &SchemaId) -> Result<String, LoadError> {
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
            _ => self
                .client
                .as_ref()
                .ok_or_else(|| LoadError::new(""))?
                .custom_content(uri)
                .map_err(LoadError::new),
        }
    }
}
