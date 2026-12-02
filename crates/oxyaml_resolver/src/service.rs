//! Each schema is loaded and resolved once and shared: `SchemaHandle` of `yamlSchemaService.js`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use oxyaml_schema::{
    LoadError, ResolveError, ResolvedSchema, SchemaId, SchemaLoader, parse_schema_value,
    resolve_schema,
};
use oxyaml_syntax::YamlDocument;
use serde_json::{Map, Value};

use crate::association::{Association, Associations};
use crate::kubernetes;
use crate::loader::{CustomSchemaProvider, Loader};
use crate::paths::is_kubernetes;

/// `FAILED_SCHEMA_CACHE_MS`: how long a schema that failed to load is not requested again.
const FAILED_SCHEMA_CACHE: Duration = Duration::from_secs(5);

/// What resolving a schema gave: the schema with its problems, or the exception yls's resolution would have thrown.
pub type Outcome = Result<ResolvedSchema, ResolveError>;

/// Metadata shown by the schema picker (`JSONSchemaDescriptionExt`).
#[derive(Clone, Debug, Default)]
pub struct SchemaDescription {
    pub name: Option<Value>,
    pub description: Option<Value>,
    pub versions: Option<Value>,
    pub from_store: bool,
}

/// `getSchemaForResource` for an association: the resolved schema and the id that becomes its `url`.
#[derive(Clone, Debug)]
pub struct Resolved {
    pub url: String,
    pub outcome: Arc<Outcome>,
    /// `resolveCustomSchema` keeps root problems when `finalizeResolvedSchema` selects a sequence item.
    pub include_errors_for_sequence: bool,
}

struct Slot {
    cell: Arc<OnceLock<Arc<Outcome>>>,
    created: Instant,
}

// The same file can combine different schemas for each Kubernetes document.
type CacheKey = (SchemaId, Option<String>);

/// The loader and the cache of resolved schemas, keyed by schema id. Shared by the workers; a worker that asks for a
/// schema another is still loading waits for it.
pub struct SchemaService<L = Loader> {
    loader: L,
    custom_schema_provider: Option<Arc<dyn CustomSchemaProvider>>,
    slots: Mutex<HashMap<CacheKey, Slot>>,
}

impl<L: SchemaLoader> SchemaService<L> {
    #[must_use]
    pub fn new(loader: L) -> Self {
        Self {
            loader,
            custom_schema_provider: None,
            slots: Mutex::default(),
        }
    }

    /// `registerCustomSchemaProvider`: the callback is consulted after modelines and `$schema`.
    #[must_use]
    pub fn with_custom_schema_provider(mut self, provider: Arc<dyn CustomSchemaProvider>) -> Self {
        self.custom_schema_provider = Some(provider);
        self
    }

    /// The loader the schemas come from.
    #[must_use]
    pub fn loader(&self) -> &L {
        &self.loader
    }

    /// `getSchemaCandidatesForResource`: select the Kubernetes schema before ranking the matching candidates.
    #[must_use]
    pub fn associate(
        &self,
        associations: &Associations,
        resource: &str,
        document: &YamlDocument,
        crd_catalog: Option<&str>,
    ) -> Option<Association> {
        self.associate_with_provider(associations, resource, document, crd_catalog, true)
    }

    /// `getSchemaIdsForResource`: an empty or failed provider response falls back to registered globs.
    #[must_use]
    pub fn associate_for_selection(
        &self,
        associations: &Associations,
        resource: &str,
        document: &YamlDocument,
        crd_catalog: Option<&str>,
    ) -> Option<Association> {
        self.associate_with_provider(associations, resource, document, crd_catalog, true)
    }

    fn associate_with_provider(
        &self,
        associations: &Associations,
        resource: &str,
        document: &YamlDocument,
        crd_catalog: Option<&str>,
        fallback_on_empty_provider: bool,
    ) -> Option<Association> {
        let provider = self.custom_schema_provider.as_ref();
        associations.for_document_with_candidates(
            resource,
            document,
            || {
                let provider = provider.filter(|provider| provider.registered())?;
                let schemas = provider.schemas(resource).unwrap_or_default();
                if fallback_on_empty_provider && schemas.is_empty() {
                    return None;
                }
                Some(Association {
                    schemas,
                    source: crate::association::Source::CustomProvider,
                })
            },
            |id| {
                let catalog = crd_catalog?;
                let uri = id.as_str();
                if !is_kubernetes(uri) {
                    return None;
                }
                let outcome = self.resolve_cached(uri.to_owned(), None, false);
                let resolved = outcome.outcome.as_ref().as_ref().ok()?;
                kubernetes::detect(document, &resolved.schema, uri, catalog)
            },
        )
    }

    /// The schema of `association` for the file `resource`.
    #[must_use]
    pub fn resolve(&self, association: &Association, resource: &str) -> Resolved {
        let (url, combined) = association.root(resource);
        if association.source == crate::association::Source::CustomProvider {
            if association.schemas.len() > 1 {
                let base = Uncached { base: &self.loader };
                let mut content = HashMap::new();
                for schema in &association.schemas {
                    let id = SchemaId::new(schema);
                    if base.registered_schema(&id).is_none() {
                        content.insert(id.clone(), base.load_uncached(&id));
                    }
                }
                let loader = Prefetched {
                    base: &base,
                    content,
                };
                Self::resolve_with_loader(url, combined.as_deref(), true, &loader)
            } else {
                self.resolve_uncached(url, combined.as_deref(), true)
            }
        } else {
            self.resolve_cached(url, combined, false)
        }
    }

    /// `getSchemaDescriptionsForResource`: catalog metadata wins; otherwise read the resolved root keywords.
    #[must_use]
    pub fn describe_schema(&self, uri: &str, load_content: bool) -> SchemaDescription {
        let metadata = self.loader.metadata(uri).filter(|metadata| {
            ["title", "description"].iter().any(|key| {
                metadata
                    .get(*key)
                    .and_then(Value::as_str)
                    .is_some_and(|value| !value.is_empty())
            })
        });
        if let Some(metadata) = metadata {
            return SchemaDescription {
                name: metadata.get("title").cloned(),
                description: metadata.get("description").cloned(),
                versions: metadata.get("versions").cloned(),
                from_store: true,
            };
        }
        if !load_content {
            return SchemaDescription::default();
        }
        let id = SchemaId::new(uri);
        let schema = self.loader.registered_schema(&id).cloned().or_else(|| {
            self.loader
                .load_uncached(&id)
                .ok()
                .and_then(|content| parse_schema_value(uri, &content))
        });
        let Some(schema) = schema else {
            return SchemaDescription::default();
        };
        SchemaDescription {
            name: schema.get("title").cloned(),
            description: schema.get("description").cloned(),
            versions: schema.get("versions").cloned(),
            from_store: false,
        }
    }

    fn resolve_cached(
        &self,
        url: String,
        combined: Option<String>,
        include_errors_for_sequence: bool,
    ) -> Resolved {
        let key = (SchemaId::new(&url), combined);
        let cell = self.cell(&key);
        let (id, combined) = &key;
        let outcome = cell.get_or_init(|| {
            Arc::new(match combined {
                Some(text) => resolve_schema(
                    &Inline {
                        base: &self.loader,
                        id,
                        text,
                    },
                    id,
                ),
                None => resolve_schema(&self.loader, id),
            })
        });
        Resolved {
            url,
            outcome: Arc::clone(outcome),
            include_errors_for_sequence,
        }
    }

    fn resolve_uncached(
        &self,
        url: String,
        combined: Option<&str>,
        include_errors_for_sequence: bool,
    ) -> Resolved {
        let loader = Uncached { base: &self.loader };
        Self::resolve_with_loader(url, combined, include_errors_for_sequence, &loader)
    }

    fn resolve_with_loader(
        url: String,
        combined: Option<&str>,
        include_errors_for_sequence: bool,
        loader: &dyn SchemaLoader,
    ) -> Resolved {
        let id = SchemaId::new(&url);
        let outcome = match combined {
            Some(text) => resolve_schema(
                &Inline {
                    base: loader,
                    id: &id,
                    text,
                },
                &id,
            ),
            None => resolve_schema(loader, &id),
        };
        Resolved {
            url,
            outcome: Arc::new(outcome),
            include_errors_for_sequence,
        }
    }

    /// Forgets every schema (settings changed).
    pub fn clear(&self) {
        self.slots().clear();
    }

    fn slots(&self) -> std::sync::MutexGuard<'_, HashMap<CacheKey, Slot>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A failed cell older than [`FAILED_SCHEMA_CACHE`] is replaced (`isFailureExpired`).
    fn cell(&self, key: &CacheKey) -> Arc<OnceLock<Arc<Outcome>>> {
        let mut slots = self.slots();
        if let Some(slot) = slots.get(key) {
            let failed = slot
                .cell
                .get()
                .is_some_and(|outcome| !matches!(&**outcome, Ok(r) if r.errors.is_empty()));
            if !(failed && slot.created.elapsed() >= FAILED_SCHEMA_CACHE) {
                return Arc::clone(&slot.cell);
            }
        }
        let cell = Arc::default();
        slots.insert(
            key.clone(),
            Slot {
                cell: Arc::clone(&cell),
                created: Instant::now(),
            },
        );
        cell
    }
}

/// A loader that answers one id from memory (the combined schema) and the rest through `base`.
struct Inline<'a, L: ?Sized> {
    base: &'a L,
    id: &'a SchemaId,
    text: &'a str,
}

impl<L: SchemaLoader + ?Sized> SchemaLoader for Inline<'_, L> {
    fn registered_schema(&self, id: &SchemaId) -> Option<&Value> {
        if id == self.id {
            None
        } else {
            self.base.registered_schema(id)
        }
    }

    fn metadata(&self, uri: &str) -> Option<&Map<String, Value>> {
        self.base.metadata(uri)
    }

    fn load(&self, id: &SchemaId) -> Result<String, LoadError> {
        if id == self.id {
            Ok(self.text.to_owned())
        } else {
            self.base.load(id)
        }
    }

    fn load_uncached(&self, id: &SchemaId) -> Result<String, LoadError> {
        if id == self.id {
            Ok(self.text.to_owned())
        } else {
            self.base.load_uncached(id)
        }
    }
}

/// A schema description and custom-provider resolution call `loadSchema` directly instead of sharing a handle.
struct Uncached<'a, L: ?Sized> {
    base: &'a L,
}

impl<L: SchemaLoader + ?Sized> SchemaLoader for Uncached<'_, L> {
    fn registered_schema(&self, id: &SchemaId) -> Option<&Value> {
        self.base.registered_schema(id)
    }

    fn metadata(&self, uri: &str) -> Option<&Map<String, Value>> {
        self.base.metadata(uri)
    }

    fn load(&self, id: &SchemaId) -> Result<String, LoadError> {
        self.base.load_uncached(id)
    }

    fn load_uncached(&self, id: &SchemaId) -> Result<String, LoadError> {
        self.base.load_uncached(id)
    }
}

/// Custom provider arrays load their root schemas in provider order before resolving references.
struct Prefetched<'a> {
    base: &'a dyn SchemaLoader,
    content: HashMap<SchemaId, Result<String, LoadError>>,
}

impl SchemaLoader for Prefetched<'_> {
    fn registered_schema(&self, id: &SchemaId) -> Option<&Value> {
        self.base.registered_schema(id)
    }

    fn metadata(&self, uri: &str) -> Option<&Map<String, Value>> {
        self.base.metadata(uri)
    }

    fn load(&self, id: &SchemaId) -> Result<String, LoadError> {
        self.content
            .get(id)
            .cloned()
            .unwrap_or_else(|| self.base.load(id))
    }

    fn load_uncached(&self, id: &SchemaId) -> Result<String, LoadError> {
        self.content
            .get(id)
            .cloned()
            .unwrap_or_else(|| self.base.load_uncached(id))
    }
}
