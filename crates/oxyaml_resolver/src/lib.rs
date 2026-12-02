//! Decides which schemas apply to a document (settings globs, modelines, inline `$schema`, `SchemaStore` catalog, Kubernetes and CRD detection) and loads them (HTTP, files, disk cache); implements `SchemaLoader`.
//!
mod association;
pub mod glob;
mod http;
mod kubernetes;
mod loader;
mod modeline;
pub mod paths;
mod service;
mod sources;

pub use association::{Association, Associations, Priority, Registration, Source};
pub use http::{Http, HttpConfig};
pub use loader::{ContentClient, CustomSchemaProvider, Loader};
pub use modeline::{dollar_schema, schema_from_modeline};
pub use oxyaml_schema::SchemaId;
pub use paths::is_kubernetes;
pub use paths::{Folder, Workspace};
pub use service::{Outcome, Resolved, SchemaDescription, SchemaService};
pub use sources::{CatalogEntry, ClientAssociation};
