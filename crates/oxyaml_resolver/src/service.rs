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

use crate::association::{Association, Associations, Source};
use crate::kubernetes::CrdCatalog;
use crate::loader::{CustomSchemaProvider, Loader};
use crate::paths::{SchemaUri, is_kubernetes};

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

impl SchemaDescription {
    fn from_keywords(keywords: &Map<String, Value>, from_store: bool) -> Self {
        Self {
            name: keywords.get("title").cloned(),
            description: keywords.get("description").cloned(),
            versions: keywords.get("versions").cloned(),
            from_store,
        }
    }
}

/// `getSchemaForResource` for an association: the resolved schema and the id that becomes its `url`.
#[derive(Clone, Debug)]
pub struct Resolved {
    pub uri: SchemaUri,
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

    /// `getSchemaCandidatesForResource` (`yamlSchemaService.js`) selects Kubernetes schemas before comparing priorities.
    #[must_use]
    pub fn associate(
        &self,
        associations: &Associations,
        resource: &str,
        document: &YamlDocument,
        crd_catalog: Option<&CrdCatalog>,
    ) -> Option<Association> {
        let provider = self.custom_schema_provider.as_ref();
        associations.for_document_with_candidates(
            resource,
            document,
            || {
                let provider = provider.filter(|provider| provider.registered())?;
                let schemas = provider.schemas(resource).unwrap_or_default();
                if schemas.is_empty() {
                    return None;
                }
                Some(Association {
                    schemas: schemas.into_iter().map(SchemaUri::new).collect(),
                    source: Source::CustomProvider,
                })
            },
            |id| {
                let catalog = crd_catalog?;
                let uri = id.as_str();
                if !is_kubernetes(uri) {
                    return None;
                }
                let outcome = self.resolve_cached(SchemaUri::new(uri), None);
                let resolved = outcome.outcome.as_ref().as_ref().ok()?;
                catalog.detect(document, &resolved.schema, id)
            },
        )
    }

    /// The schema of `association` for the file `resource`.
    #[must_use]
    pub fn resolve(&self, association: &Association, resource: &str) -> Resolved {
        let (uri, combined) = association.root(resource);
        if association.source != Source::CustomProvider {
            return self.resolve_cached(uri, combined);
        }
        let mut loader = Uncached {
            base: &self.loader,
            prefetched: HashMap::new(),
        };
        // Provider arrays load every root in order before resolving any references.
        if association.schemas.len() > 1 {
            for schema in &association.schemas {
                let id = schema.id();
                if loader.registered_schema(id).is_none() {
                    loader
                        .prefetched
                        .insert(id.clone(), self.loader.load_uncached(id));
                }
            }
        }
        let outcome = resolve_root(&loader, uri.id(), combined.as_deref());
        Resolved {
            uri,
            outcome: Arc::new(outcome),
            include_errors_for_sequence: true,
        }
    }

    /// `getSchemaDescriptionsForResource`: catalog metadata wins; otherwise read the resolved root keywords.
    #[must_use]
    pub fn describe_schema(&self, uri: &SchemaUri, load_content: bool) -> SchemaDescription {
        let metadata = self.loader.metadata(uri.as_str()).filter(|metadata| {
            ["title", "description"].iter().any(|key| {
                metadata
                    .get(*key)
                    .and_then(Value::as_str)
                    .is_some_and(|value| !value.is_empty())
            })
        });
        if let Some(metadata) = metadata {
            return SchemaDescription::from_keywords(metadata, true);
        }
        if !load_content {
            return SchemaDescription::default();
        }
        let id = uri.id();
        let schema = self.loader.registered_schema(id).cloned().or_else(|| {
            self.loader
                .load_uncached(id)
                .ok()
                .and_then(|content| parse_schema_value(uri.as_str(), &content))
        });
        schema
            .as_ref()
            .and_then(Value::as_object)
            .map_or_else(SchemaDescription::default, |keywords| {
                SchemaDescription::from_keywords(keywords, false)
            })
    }

    fn resolve_cached(&self, uri: SchemaUri, combined: Option<String>) -> Resolved {
        let key = (uri.id().clone(), combined);
        let cell = self.cell(&key);
        let (id, combined) = &key;
        let outcome =
            cell.get_or_init(|| Arc::new(resolve_root(&self.loader, id, combined.as_deref())));
        Resolved {
            uri,
            outcome: Arc::clone(outcome),
            include_errors_for_sequence: false,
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

fn resolve_root(loader: &dyn SchemaLoader, id: &SchemaId, combined: Option<&str>) -> Outcome {
    match combined {
        Some(text) => resolve_schema(
            &Inline {
                base: loader,
                id,
                text,
            },
            id,
        ),
        None => resolve_schema(loader, id),
    }
}

/// A loader that answers one id from memory (the combined schema) and the rest through `base`.
struct Inline<'a> {
    base: &'a dyn SchemaLoader,
    id: &'a SchemaId,
    text: &'a str,
}

impl SchemaLoader for Inline<'_> {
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
struct Uncached<'a> {
    base: &'a dyn SchemaLoader,
    prefetched: HashMap<SchemaId, Result<String, LoadError>>,
}

impl SchemaLoader for Uncached<'_> {
    fn registered_schema(&self, id: &SchemaId) -> Option<&Value> {
        self.base.registered_schema(id)
    }

    fn metadata(&self, uri: &str) -> Option<&Map<String, Value>> {
        self.base.metadata(uri)
    }

    fn load(&self, id: &SchemaId) -> Result<String, LoadError> {
        self.prefetched
            .get(id)
            .cloned()
            .unwrap_or_else(|| self.base.load_uncached(id))
    }
}
