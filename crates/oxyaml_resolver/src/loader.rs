//! `schemaRequestHandler` (`services/schemaRequestHandler.js`): the content of a schema URL.

use std::collections::HashMap;
use std::fs::{File, Metadata};
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Instant;

use oxyaml_schema::{LoadError, SchemaId, SchemaLoader};
use oxyaml_settings::HttpSettings;
use serde_json::{Map, Value};
use url::Url;

use crate::http::{Http, MAX_BODY};
use crate::paths::{EMPTY_SCHEMA_URL, SchemaUri};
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

/// Loads `file:` URLs from disk, http(s) URLs through the client when registered, and other schemes through the client.
pub struct Loader {
    client: Option<Arc<dyn ContentClient>>,
    http: Arc<Http>,
    inline: HashMap<SchemaId, Value>,
    metadata: HashMap<SchemaUri, Map<String, Value>>,
    overrides: RwLock<HashMap<SchemaId, Value>>,
    content_cache: RwLock<HashMap<SchemaId, String>>,
}

impl Default for Loader {
    /// No client, no cache directory: tests.
    fn default() -> Self {
        Self::new(
            None,
            Arc::new(Http::new(
                &HttpSettings {
                    proxy: String::new(),
                    proxy_strict_ssl: false,
                },
                None,
            )),
        )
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
            overrides: RwLock::default(),
            content_cache: RwLock::default(),
        }
    }

    /// `getResolvedSchema`: content from an inline registration, saved modification, or schema request.
    ///
    /// # Errors
    ///
    /// The schema content cannot be loaded or is not valid JSON.
    /// shortcut: edits use JSON only, reuse the schema parser when clients edit YAML or JSONC schemas.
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
        let content = self.cached_content(id).map_or_else(|| self.load(id), Ok)?;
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
            .filter_map(|entry| Some((entry.registration.uri.id().clone(), entry.schema?)))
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
        self.load_cached(id, None)
    }

    fn load_with_deadline(&self, id: &SchemaId, deadline: Instant) -> Result<String, LoadError> {
        self.load_cached(id, Some(deadline))
    }

    fn load_uncached(&self, id: &SchemaId) -> Result<String, LoadError> {
        self.load_override(id)
            .unwrap_or_else(|| self.load_source(id, None))
    }

    fn load_uncached_with_deadline(
        &self,
        id: &SchemaId,
        deadline: Instant,
    ) -> Result<String, LoadError> {
        self.load_override(id)
            .unwrap_or_else(|| self.load_source(id, Some(deadline)))
    }

    fn invalidate(&self, id: &SchemaId) -> bool {
        self.content_cache
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id)
            .is_some()
    }
}

impl Loader {
    fn load_cached(&self, id: &SchemaId, deadline: Option<Instant>) -> Result<String, LoadError> {
        if let Some(content) = self.load_override(id) {
            return content;
        }
        if let Some(content) = self.cached_content(id) {
            return Ok(content);
        }
        let content = self.load_source(id, deadline)?;
        self.content_cache
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id.clone(), content.clone());
        Ok(content)
    }

    fn cached_content(&self, id: &SchemaId) -> Option<String> {
        self.content_cache
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned()
    }

    fn load_override(&self, id: &SchemaId) -> Option<Result<String, LoadError>> {
        let overrides = self
            .overrides
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let value = overrides.get(id)?;
        Some(serde_json::to_string(value).map_err(|error| LoadError::new(error.to_string())))
    }

    /// `schemaRequestHandler` (`schemaRequestHandler.js`).
    fn load_source(&self, id: &SchemaId, deadline: Option<Instant>) -> Result<String, LoadError> {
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
                .and_then(|path| read_schema_file(&path))
                .unwrap_or_default()),
            "vscode" if uri == EMPTY_SCHEMA_URL => Ok("true".to_owned()),
            "http" | "https" => match &self.client {
                Some(client) if client.registered() => client.content(uri).map_err(LoadError::new),
                _ => self.http.fetch_until(uri, deadline).map_err(LoadError::new),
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

fn read_schema_file(path: &Path) -> Option<String> {
    let supported = |m: Metadata| m.is_file() && m.len() <= MAX_BODY;
    if !supported(path.metadata().ok()?) {
        return None;
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // A path can become a FIFO between metadata and open.
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path).ok()?;
    if !supported(file.metadata().ok()?) {
        return None;
    }
    let mut bytes = Vec::new();
    (&file).take(MAX_BODY).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 == MAX_BODY && file.metadata().ok()?.len() > MAX_BODY {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}
