//! Each schema is loaded and resolved once and shared: `SchemaHandle` of `yamlSchemaService.js`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use oxyaml_schema::{
    LoadError, ResolveError, ResolvedSchema, SchemaId, SchemaLoader, resolve_schema,
};

use crate::association::Association;
use crate::loader::Loader;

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

/// The loader and the cache of resolved schemas, keyed by schema id. Shared by the workers; a worker that asks for a
/// schema another is still loading waits for it.
pub struct SchemaService<L = Loader> {
    loader: L,
    slots: Mutex<HashMap<SchemaId, Slot>>,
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

    /// The schema of `association` for the file `resource`.
    #[must_use]
    pub fn resolve(&self, association: &Association, resource: &str) -> Resolved {
        let (url, combined) = association.root(resource);
        let id = SchemaId::new(&url);
        let cell = self.cell(&id);
        let outcome = cell.get_or_init(|| {
            Arc::new(match &combined {
                Some(text) => resolve_schema(
                    &Inline {
                        base: &self.loader,
                        id: &id,
                        text,
                    },
                    &id,
                ),
                None => resolve_schema(&self.loader, &id),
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

    fn slots(&self) -> std::sync::MutexGuard<'_, HashMap<SchemaId, Slot>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The cell of `id`; a failed one older than [`FAILED_SCHEMA_CACHE`] is replaced (`isFailureExpired`).
    fn cell(&self, id: &SchemaId) -> Arc<OnceLock<Arc<Outcome>>> {
        let mut slots = self.slots();
        if let Some(slot) = slots.get(id) {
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
            id.clone(),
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
    fn load(&self, id: &SchemaId) -> Result<String, LoadError> {
        if id == self.id {
            Ok(self.text.to_owned())
        } else {
            self.base.load(id)
        }
    }
}
