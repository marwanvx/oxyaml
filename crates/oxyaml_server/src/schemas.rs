//! The schema side of a session: which schemas apply to a file and the cache of resolved schemas.

use std::sync::Arc;

use gen_lsp_types::Uri;
use oxyaml_resolver::{
    Associations, Http, HttpConfig, Loader, Resolved, SchemaService, Workspace, is_kubernetes,
    schema_from_modeline,
};
use oxyaml_settings::{SchemaAssociation, Settings};
use oxyaml_syntax::ParsedFile;

use crate::outgoing::ClientContent;

/// What `getSchemaForResource` found for each YAML document of a file, and whether the file is a Kubernetes association.
pub(crate) struct FileResolution {
    /// The schema of each document and whether the document is Kubernetes (`YAMLDocument.isKubernetes`).
    pub(crate) documents: Vec<Option<(Resolved, bool)>>,
    pub(crate) kubernetes: bool,
}

/// Built from `yaml.schemas`, `yaml.disableSchemaDetection` and the workspace folders; replaced when they change,
/// which drops every cached schema.
pub(crate) struct SchemaState {
    schemas: Vec<SchemaAssociation>,
    disable_detection: Vec<String>,
    kubernetes_version: Option<String>,
    http: HttpConfig,
    workspace: Workspace,
    associations: Associations,
    service: SchemaService,
}

fn http_config(settings: &Settings) -> HttpConfig {
    HttpConfig {
        proxy: settings.http.proxy.clone(),
        strict_ssl: settings.http.proxy_strict_ssl,
    }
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
            disable_detection: settings.disable_schema_detection.clone(),
            kubernetes_version: settings.kubernetes_version.clone(),
            http: http_config(settings),
            workspace: workspace.clone(),
            associations: Associations::from_settings(settings, workspace),
            service: SchemaService::new(Loader::new(
                Some(Arc::clone(content) as _),
                Arc::new(Http::new(&http_config(settings), Http::cache_dir())),
            )),
        }
    }

    /// Whether this state was built from the same schema settings and workspace.
    pub(crate) fn is_current(&self, settings: &Settings, workspace: &Workspace) -> bool {
        self.schemas == settings.schemas
            && self.disable_detection == settings.disable_schema_detection
            && self.kubernetes_version == settings.kubernetes_version
            && self.http == http_config(settings)
            && self.workspace == *workspace
    }

    /// `getSchemaForResource` for each YAML document of `file`: loaded and resolved on first use (blocks while it loads).
    pub(crate) fn resolve(&self, uri: &Uri, file: &ParsedFile) -> FileResolution {
        let resource = uri.as_str();
        let kubernetes = self.associations.is_kubernetes_document(resource);
        let documents = file
            .documents
            .iter()
            .map(|document| {
                let association = self
                    .associations
                    .for_document(resource, document, || None)?;
                let modeline_kubernetes =
                    schema_from_modeline(&document.header_comments).is_some_and(is_kubernetes);
                Some((
                    self.service.resolve(&association, resource),
                    kubernetes || modeline_kubernetes,
                ))
            })
            .collect();
        FileResolution {
            documents,
            kubernetes,
        }
    }
}
