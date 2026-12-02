//! `schemaRequestHandler` (`services/schemaRequestHandler.js`): the content of a schema URL.

use std::sync::Arc;

use oxyaml_schema::{LoadError, SchemaId, SchemaLoader};
use url::Url;

use crate::http::{Http, HttpConfig};
use crate::paths::EMPTY_SCHEMA_URL;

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
        Self { client, http }
    }
}

impl SchemaLoader for Loader {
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
