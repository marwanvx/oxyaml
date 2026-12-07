//! Decides which schemas apply to a document (settings globs, modelines, inline `$schema`, `SchemaStore` catalog, Kubernetes and CRD detection) and loads them (HTTP, files, disk cache); implements `SchemaLoader`.
mod association;
pub mod glob;
mod http;
mod kubernetes;
mod loader;
mod modeline;
mod paths;
mod service;
mod sources;

pub use association::{
    Association, Associations, Priority, Registration, ResourceAssociations, Source,
};
pub use http::Http;
pub use kubernetes::{CrdCatalog, LocalCrd, LocalCrds, convert_openapi_v3_schema};
pub use loader::{ContentClient, CustomSchemaProvider, Loader};
pub use modeline::schema_from_modeline;
pub use oxyaml_schema::SchemaId;
pub use paths::{Folder, SchemaUri, Workspace, is_kubernetes};
pub use service::{
    AssociateAttempt, FetchTask, Outcome, ResolveAttempt, Resolved, SchemaDescription,
    SchemaService, Waiter,
};
pub use sources::{CatalogEntry, ClientAssociation};
