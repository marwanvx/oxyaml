//! Each schema is loaded and resolved once and shared: `SchemaHandle` of `yamlSchemaService.js`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use oxyaml_schema::{
    LoadError, ResolveError, ResolvedSchema, SchemaId, SchemaLoader, resolve_schema,
};
use oxyaml_syntax::YamlDocument;
use serde_json::{Map, Value};

use crate::association::{Association, Associations};
use crate::kubernetes;
use crate::loader::Loader;
use crate::paths::is_kubernetes;

/// `FAILED_SCHEMA_CACHE_MS`: how long a schema that failed to load is not requested again.
const FAILED_SCHEMA_CACHE: Duration = Duration::from_secs(5);

/// What resolving a schema gave: the schema with its problems, or the exception yls's resolution would have thrown.
pub type Outcome = Result<ResolvedSchema, ResolveError>;

/// `getSchemaForResource` for an association: the resolved schema and the id that becomes its `url`.
#[derive(Clone, Debug)]
pub struct Resolved {
    pub url: String,
    pub outcome: Arc<Outcome>,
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
    slots: Mutex<HashMap<CacheKey, Slot>>,
}

impl<L: SchemaLoader> SchemaService<L> {
    #[must_use]
    pub fn new(loader: L) -> Self {
        Self {
            loader,
            slots: Mutex::default(),
        }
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
        associations.for_document_with_candidates(
            resource,
            document,
            || None,
            |id| {
                let catalog = crd_catalog?;
                let uri = id.as_str();
                if !is_kubernetes(uri) {
                    return None;
                }
                let outcome = self.resolve_cached(uri.to_owned(), None);
                let resolved = outcome.outcome.as_ref().as_ref().ok()?;
                kubernetes::detect(document, &resolved.schema, uri, catalog)
            },
        )
    }

    /// The schema of `association` for the file `resource`.
    #[must_use]
    pub fn resolve(&self, association: &Association, resource: &str) -> Resolved {
        let (url, combined) = association.root(resource);
        self.resolve_cached(url, combined)
    }

    fn resolve_cached(&self, url: String, combined: Option<String>) -> Resolved {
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
struct Inline<'a, L> {
    base: &'a L,
    id: &'a SchemaId,
    text: &'a str,
}

impl<L: SchemaLoader> SchemaLoader for Inline<'_, L> {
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
}
