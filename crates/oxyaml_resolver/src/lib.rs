//! Decides which schemas apply to a document (settings globs, modelines, inline `$schema`, `SchemaStore` catalog, Kubernetes and CRD detection) and loads them (HTTP, files, disk cache); implements `SchemaLoader`.
//!
//! So far: the associations of `yaml.schemas` ([`Associations`], matched with the picomatch port in [`glob`]), schema
//! URL and path resolution ([`paths`]), a loader for `file:` URLs and for URLs the client answers through
//! `vscode/content` ([`Loader`]), and a cache that loads and resolves each schema once ([`SchemaService`]).
//! Modelines, `$schema`, the store, Kubernetes and the network come with later tasks.

mod association;
pub mod glob;
mod loader;
pub mod paths;
mod service;

pub use association::{Association, Associations, Source};
pub use loader::{ContentClient, Loader};
pub use paths::{Folder, Workspace};
pub use service::{Outcome, Resolved, SchemaService};
