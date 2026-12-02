//! The schema side of a session: which schemas apply to a file and the cache of resolved schemas.

use std::sync::Arc;

use gen_lsp_types::Uri;
use oxyaml_resolver::{Associations, Loader, Resolved, SchemaService, Workspace};
use oxyaml_settings::{SchemaAssociation, Settings};

use crate::outgoing::ClientContent;

/// Built from `yaml.schemas`; replaced when they change, which drops every cached schema.
pub(crate) struct SchemaState {
    schemas: Vec<SchemaAssociation>,
    kubernetes_version: Option<String>,
    associations: Associations,
    service: SchemaService,
}

impl std::fmt::Debug for SchemaState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SchemaState({} associations)", self.schemas.len())
    }
}

impl SchemaState {
    pub(crate) fn new(
        settings: &Settings,
        workspace: &Workspace,
        content: &Arc<ClientContent>,
    ) -> Self {
        Self {
            schemas: settings.schemas.clone(),
            kubernetes_version: settings.kubernetes_version.clone(),
            associations: Associations::from_settings(settings, workspace),
            service: SchemaService::new(Loader::new(Some(Arc::clone(content) as _))),
        }
    }

    /// Whether this state was built from the same schema settings.
    pub(crate) fn is_current(&self, settings: &Settings) -> bool {
        self.schemas == settings.schemas && self.kubernetes_version == settings.kubernetes_version
    }

    /// `getSchemaForResource`: the schema for the file, loaded and resolved on first use (blocks while it loads).
    pub(crate) fn resolve(&self, uri: &Uri) -> Option<Resolved> {
        let association = self.associations.for_resource(uri.as_str())?;
        Some(self.service.resolve(&association, uri.as_str()))
    }
}
