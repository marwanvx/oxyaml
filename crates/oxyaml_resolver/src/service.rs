//! Each schema is loaded and resolved once and shared: `SchemaHandle` of `yamlSchemaService.js`.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use oxyaml_schema::{
    LoadError, ResolveError, ResolvedSchema, SchemaId, SchemaLoader, parse_schema_value,
    resolve_schema,
};
use oxyaml_syntax::YamlDocument;
use serde_json::{Map, Value};

use crate::association::{Association, Associations, ResourceAssociations, Source};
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

/// An open document waiting on an in-flight schema fetch.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Waiter {
    pub resource: String,
    pub document_id: u64,
}

/// An uncached schema load handed to a fetch worker.
pub struct FetchTask {
    key: CacheKey,
    slot_id: u64,
    ready: Arc<OnceLock<Arc<Outcome>>>,
}

/// Result of looking up a schema without blocking on network or disk I/O.
pub enum ResolveAttempt {
    Ready(Resolved),
    Pending(Option<FetchTask>),
}

/// Result of associating a document without blocking on Kubernetes schema loading.
pub enum AssociateAttempt {
    Ready(Option<Association>),
    Pending(Vec<FetchTask>),
}

struct Slot {
    id: u64,
    ready: Arc<OnceLock<Arc<Outcome>>>,
    failed_at: Option<Instant>,
    waiters: Vec<Waiter>,
}

// The same file can combine different schemas for each Kubernetes document.
type CacheKey = (SchemaId, Option<String>);

/// The loader and the cache of resolved schemas, keyed by schema id. Shared by the workers; a worker that asks for a
/// schema another is still loading waits for it.
pub struct SchemaService<L = Loader> {
    loader: L,
    custom_schema_provider: Option<Arc<dyn CustomSchemaProvider>>,
    slots: Mutex<HashMap<CacheKey, Slot>>,
    next_slot_id: AtomicU64,
}

impl<L: SchemaLoader> SchemaService<L> {
    #[must_use]
    pub fn new(loader: L) -> Self {
        Self {
            loader,
            custom_schema_provider: None,
            slots: Mutex::default(),
            next_slot_id: AtomicU64::new(1),
        }
    }

    /// `registerCustomSchemaProvider`: the callback is consulted after modelines and `$schema`.
    #[must_use]
    pub fn with_custom_schema_provider(mut self, provider: Arc<dyn CustomSchemaProvider>) -> Self {
        self.custom_schema_provider = Some(provider);
        self
    }

    /// Whether a client `custom/schema/request` provider is registered.
    #[must_use]
    pub fn has_custom_schema_provider(&self) -> bool {
        self.custom_schema_provider
            .as_ref()
            .is_some_and(|provider| provider.registered())
    }

    /// The loader the schemas come from.
    #[must_use]
    pub fn loader(&self) -> &L {
        &self.loader
    }

    fn custom_provider_association(&self, resource: &str) -> Option<Association> {
        let provider = self
            .custom_schema_provider
            .as_ref()
            .filter(|provider| provider.registered())?;
        let schemas = provider.schemas(resource).unwrap_or_default();
        if schemas.is_empty() {
            return None;
        }
        Some(Association {
            schemas: schemas.into_iter().map(SchemaUri::new).collect(),
            source: Source::CustomProvider,
        })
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
        self.associate_matched(
            &associations.matching_resource(resource),
            document,
            crd_catalog,
        )
    }

    #[must_use]
    pub fn associate_matched(
        &self,
        associations: &ResourceAssociations<'_>,
        document: &YamlDocument,
        crd_catalog: Option<&CrdCatalog>,
    ) -> Option<Association> {
        let resource = associations.resource;
        associations.for_document_with_candidates(
            document,
            || self.custom_provider_association(resource),
            |id| {
                let catalog = crd_catalog?;
                let uri = id.as_str();
                if !is_kubernetes(uri) {
                    return None;
                }
                if let Some(local) = catalog.detect_local(document) {
                    return Some(local);
                }
                let outcome = self.resolve_cached(SchemaUri::new(uri), None);
                let resolved = outcome.outcome.as_ref().as_ref().ok()?;
                catalog.detect(document, &resolved.schema, id)
            },
        )
    }

    /// Non-blocking variant of [`Self::associate`]: starts fetching any uncached Kubernetes schema
    /// instead of waiting on the caller's thread.
    #[must_use]
    pub fn try_associate(
        &self,
        associations: &ResourceAssociations<'_>,
        document: &YamlDocument,
        crd_catalog: Option<&CrdCatalog>,
        waiter: &Waiter,
    ) -> AssociateAttempt {
        let mut waiting = false;
        let mut pending = Vec::new();
        let association = associations.for_document_with_candidates(
            document,
            || self.custom_provider_association(associations.resource),
            |id| {
                let catalog = crd_catalog?;
                let uri = id.as_str();
                if !is_kubernetes(uri) {
                    return None;
                }
                if let Some(local) = catalog.detect_local(document) {
                    return Some(local);
                }
                match self.try_resolve_cached(SchemaUri::new(uri), None, waiter) {
                    ResolveAttempt::Ready(outcome) => {
                        let resolved = outcome.outcome.as_ref().as_ref().ok()?;
                        catalog.detect(document, &resolved.schema, id)
                    }
                    ResolveAttempt::Pending(task) => {
                        waiting = true;
                        if let Some(task) = task {
                            pending.push(task);
                        }
                        None
                    }
                }
            },
        );
        if waiting {
            AssociateAttempt::Pending(pending)
        } else {
            AssociateAttempt::Ready(association)
        }
    }

    /// The schema of `association` for the file `resource`.
    #[must_use]
    pub fn resolve(&self, association: &Association, resource: &str) -> Resolved {
        let (uri, combined) = association.root(resource);
        if association.source != Source::CustomProvider {
            return self.resolve_cached(uri, combined);
        }
        self.resolve_custom_provider(association, uri, combined.as_deref())
    }

    /// Non-blocking variant of [`Self::resolve`]: returns cached outcomes immediately and emits a
    /// [`FetchTask`] for the first waiter on an uncached slot.
    #[must_use]
    pub fn try_resolve(
        &self,
        association: &Association,
        resource: &str,
        waiter: &Waiter,
    ) -> ResolveAttempt {
        let (uri, combined) = association.root(resource);
        if association.source != Source::CustomProvider {
            return self.try_resolve_cached(uri, combined, waiter);
        }
        ResolveAttempt::Ready(self.resolve_custom_provider(association, uri, combined.as_deref()))
    }

    fn resolve_custom_provider(
        &self,
        association: &Association,
        uri: SchemaUri,
        combined: Option<&str>,
    ) -> Resolved {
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
        let outcome = resolve_root(&loader, uri.id(), combined);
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
        let (slot_id, ready) = self.slot_for(&key);
        let outcome =
            ready.get_or_init(|| Arc::new(resolve_root(&self.loader, &key.0, key.1.as_deref())));
        if !is_ok_outcome(outcome) {
            let mut slots = self.slots();
            if let Some(slot) = slots.get_mut(&key)
                && slot.id == slot_id
                && slot.failed_at.is_none()
            {
                slot.failed_at = Some(Instant::now());
            }
        }
        Resolved {
            uri,
            outcome: Arc::clone(outcome),
            include_errors_for_sequence: false,
        }
    }

    fn try_resolve_cached(
        &self,
        uri: SchemaUri,
        combined: Option<String>,
        waiter: &Waiter,
    ) -> ResolveAttempt {
        let key = (uri.id().clone(), combined);
        let mut slots = self.slots();
        if let Some(slot) = slots.get_mut(&key) {
            if let Some(outcome) = slot.ready.get() {
                if !is_expired(outcome, slot.failed_at) {
                    return ResolveAttempt::Ready(Resolved {
                        uri,
                        outcome: Arc::clone(outcome),
                        include_errors_for_sequence: false,
                    });
                }
            } else {
                // A blocking resolver may have created this slot without a fetch to wake push diagnostics.
                let task = slot.waiters.is_empty().then(|| FetchTask {
                    key,
                    slot_id: slot.id,
                    ready: Arc::clone(&slot.ready),
                });
                if !slot.waiters.contains(waiter) {
                    slot.waiters.push(waiter.clone());
                }
                return ResolveAttempt::Pending(task);
            }
        }
        let (slot_id, ready) = self.insert_slot(&mut slots, &key, Some(waiter.clone()));
        ResolveAttempt::Pending(Some(FetchTask {
            key,
            slot_id,
            ready,
        }))
    }

    /// Runs a [`FetchTask`] on a fetch worker and returns the waiters if this slot is still current.
    #[must_use]
    pub fn run_fetch(&self, task: &FetchTask) -> Vec<Waiter> {
        let outcome = task.ready.get_or_init(|| {
            let result = catch_unwind(AssertUnwindSafe(|| {
                resolve_root(&self.loader, &task.key.0, task.key.1.as_deref())
            }))
            .unwrap_or_else(|_| {
                Err(ResolveError::Thrown(
                    "schema resolution panicked".to_owned(),
                ))
            });
            Arc::new(result)
        });
        let failed_at = (!is_ok_outcome(outcome)).then(Instant::now);
        let mut slots = self.slots();
        let Some(slot) = slots.get_mut(&task.key) else {
            return Vec::new();
        };
        if slot.id != task.slot_id {
            return Vec::new();
        }
        slot.failed_at = failed_at;
        std::mem::take(&mut slot.waiters)
    }

    /// `onResourceChange` (`yamlSchemaService.js`): clears `id` and every resolved schema that
    /// depends on it. Returns `true` if any cached schema was cleared.
    #[must_use]
    pub fn reset_schema(&self, id: &SchemaId) -> bool {
        let invalidated_content = self.loader.invalidate(id);
        let mut slots = self.slots();
        let mut cleared = false;
        slots.retain(|(schema_id, _), slot| {
            let matches = schema_id == id
                || match slot.ready.get() {
                    Some(outcome) => match outcome.as_ref() {
                        Ok(resolved) => resolved.dependencies.contains(id),
                        Err(_) => invalidated_content,
                    },
                    None => invalidated_content,
                };
            if matches {
                cleared = true;
            }
            !matches
        });
        cleared
    }

    /// Forgets every schema (settings changed).
    pub fn clear(&self) {
        self.slots().clear();
    }

    fn slots(&self) -> std::sync::MutexGuard<'_, HashMap<CacheKey, Slot>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A failed cell older than [`FAILED_SCHEMA_CACHE`] is replaced (`isFailureExpired`).
    fn slot_for(&self, key: &CacheKey) -> (u64, Arc<OnceLock<Arc<Outcome>>>) {
        let mut slots = self.slots();
        if let Some(slot) = slots.get(key) {
            let expired = slot
                .ready
                .get()
                .is_some_and(|outcome| is_expired(outcome, slot.failed_at));
            if !expired {
                return (slot.id, Arc::clone(&slot.ready));
            }
        }
        self.insert_slot(&mut slots, key, None)
    }

    fn insert_slot(
        &self,
        slots: &mut HashMap<CacheKey, Slot>,
        key: &CacheKey,
        waiter: Option<Waiter>,
    ) -> (u64, Arc<OnceLock<Arc<Outcome>>>) {
        let id = self.next_slot_id.fetch_add(1, Ordering::Relaxed);
        let ready = Arc::default();
        slots.insert(
            key.clone(),
            Slot {
                id,
                ready: Arc::clone(&ready),
                failed_at: None,
                waiters: waiter.into_iter().collect(),
            },
        );
        (id, ready)
    }
}

fn is_ok_outcome(outcome: &Outcome) -> bool {
    matches!(outcome, Ok(resolved) if resolved.errors.is_empty())
}

fn is_expired(outcome: &Outcome, failed_at: Option<Instant>) -> bool {
    !is_ok_outcome(outcome) && failed_at.is_some_and(|t| t.elapsed() >= FAILED_SCHEMA_CACHE)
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

    fn load_with_deadline(&self, id: &SchemaId, deadline: Instant) -> Result<String, LoadError> {
        if id == self.id {
            Ok(self.text.to_owned())
        } else {
            self.base.load_with_deadline(id, deadline)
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

    fn load_with_deadline(&self, id: &SchemaId, deadline: Instant) -> Result<String, LoadError> {
        self.prefetched
            .get(id)
            .cloned()
            .unwrap_or_else(|| self.base.load_uncached_with_deadline(id, deadline))
    }
}
