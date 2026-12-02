//! Decides which schemas apply to a document (settings globs, modelines, inline `$schema`, `SchemaStore` catalog, Kubernetes and CRD detection) and loads them (HTTP, files, disk cache); implements `SchemaLoader`.
//!
//! So far: the associations of `yaml.schemas` and `yaml.disableSchemaDetection` ([`Associations`], matched with the
//! picomatch port in [`glob`], with the yls priorities), modelines and inline `$schema` per YAML document, schema
//! URL and path resolution ([`paths`]), a loader for `file:` URLs and for URLs the client answers through
//! `vscode/content` ([`Loader`]), and a cache that loads and resolves each schema once ([`SchemaService`]).
//! The store, the CRD store and the network come with later tasks.

mod association;
pub mod glob;
mod http;
mod loader;
mod modeline;
pub mod paths;
mod service;

pub use association::{Association, Associations, Priority, Registration, Source};
pub use http::{Http, HttpConfig};
pub use loader::{ContentClient, Loader};
pub use modeline::{dollar_schema, schema_from_modeline};
pub use paths::is_kubernetes;
pub use paths::{Folder, Workspace};
pub use service::{Outcome, Resolved, SchemaService};
