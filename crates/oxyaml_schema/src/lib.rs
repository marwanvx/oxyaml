//! JSON Schema model and validator (draft-04/07/2019-09/2020-12) over YAML trees with the same messages and best-match rules as yaml-language-server; defines the `SchemaLoader` trait, does no I/O.
//!
//! Schema model and `$ref` resolution port yls's `yamlSchemaService.js`
//! (`loadSchema`, `resolveSchemaContent`, `ResolvedSchema.getSection`):
//! - [`Arena`]/[`Val`]: yls mutates JS objects (`_merge` shares sub-objects between the referencing node and the `$ref`
//!   target), so resolution runs on an arena of keyword maps where shared references and cycles are plain indices;
//! - [`Schema`]: the frozen arena, shared as `Arc`; the validator reads it through [`Schema::node`];
//! - [`resolve_schema`]: loads a [`SchemaId`] through a [`SchemaLoader`] and resolves every reference;
//! - [`validate`]: validates YAML documents against a resolved [`Schema`].

mod arena;
pub(crate) mod fast;
mod fingerprint;
mod id;
mod meta;
mod resolve;
mod schema;
mod text;
mod validate;

use std::sync::Arc;
use std::time::Instant;

pub use arena::{Arena, ArrRef, Map, SchemaRef, Val};
pub use fingerprint::{Fingerprint, fingerprint};
pub use id::SchemaId;
pub use resolve::{MAX_EXTERNAL_DEPTH, ResolveError, resolve_schema};
pub use schema::{Node as SchemaNode, Schema, Section};
pub use text::{parse_schema_json, parse_schema_value, parse_yaml_documents_json};
pub use validate::{
    ERROR_CODE_ENUM_VALUE_MISMATCH, ERROR_CODE_PROPERTY_EXPECTED, ERROR_CODE_UNDEFINED, MAX_DEPTH,
    MAX_STEPS, Problem, ProblemData, SchemaDraft, SchemaMatch, Severity, ValidationOptions,
    ValidationReplay, Validator, validate,
};

/// yls `ErrorCode.SchemaResolveError`; load errors add the loader's code to it.
pub const SCHEMA_RESOLVE_ERROR: u32 = 0x1_0000;

/// A schema could not be loaded; the text is what yls shows after `Unable to load schema from '<url>': `.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
#[error("{message}")]
pub struct LoadError {
    pub message: String,
    /// Added to [`SCHEMA_RESOLVE_ERROR`] (yls: an error code below 0x10000, for example an HTTP status).
    pub code: u16,
}

impl LoadError {
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        LoadError {
            message: message.into(),
            code: 0,
        }
    }
}

/// Fetches the text of a schema. Implemented by `oxyaml_resolver` (files, HTTP, caches); this crate does no I/O.
/// Resolution runs on worker threads and calls it synchronously.
pub trait SchemaLoader {
    /// # Errors
    /// The schema cannot be read; yls shows the message as the reason.
    fn load(&self, id: &SchemaId) -> Result<String, LoadError>;

    /// Loads a schema with the resolution's I/O deadline when the source supports one.
    ///
    /// # Errors
    /// The schema cannot be read, as with [`Self::load`].
    fn load_with_deadline(&self, id: &SchemaId, _deadline: Instant) -> Result<String, LoadError> {
        self.load(id)
    }

    /// `loadSchema` calls that bypass a cached `SchemaHandle`; loaders without their own cache can use `load`.
    ///
    /// # Errors
    ///
    /// The schema cannot be read, as with [`Self::load`].
    fn load_uncached(&self, id: &SchemaId) -> Result<String, LoadError> {
        self.load(id)
    }

    /// Like [`Self::load_uncached`] with the resolution's I/O deadline.
    ///
    /// # Errors
    /// The schema cannot be read, as with [`Self::load`].
    fn load_uncached_with_deadline(
        &self,
        id: &SchemaId,
        _deadline: Instant,
    ) -> Result<String, LoadError> {
        self.load_uncached(id)
    }

    /// Schema content registered in memory by the client.
    fn registered_schema(&self, _id: &SchemaId) -> Option<&serde_json::Value> {
        None
    }

    /// `SchemaStore` metadata that overrides the corresponding top-level keywords.
    fn metadata(&self, _uri: &str) -> Option<&serde_json::Map<String, serde_json::Value>> {
        None
    }

    /// Drops any cached content for `id` so the next load reads from its source again.
    fn invalidate(&self, _id: &SchemaId) -> bool {
        false
    }
}

/// A problem found while loading or resolving a schema, in yls's order and text (yls `toDiagnostic`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ResolveDiagnostic {
    pub message: String,
    pub code: u32,
    /// The URL the problem belongs to (`relatedInformation`).
    pub related_uri: Option<String>,
}

/// yls `ResolvedSchema`.
#[derive(Debug)]
pub struct ResolvedSchema {
    pub schema: Arc<Schema>,
    pub errors: Vec<ResolveDiagnostic>,
    /// The documents the resolution loaded or read (yls `dependencies`), for invalidation when one changes.
    pub dependencies: Vec<SchemaId>,
}
