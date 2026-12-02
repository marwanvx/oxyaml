//! The schema side of a session: which schemas apply to a file and the cache of resolved schemas.

use std::sync::{Arc, PoisonError, RwLock};

use gen_lsp_types::Uri;
use oxyaml_resolver::{
    Associations, CatalogEntry, ClientAssociation, Http, HttpConfig, Loader, Resolved,
    SchemaService, Workspace, is_kubernetes, schema_from_modeline,
};
use oxyaml_settings::Settings;
use oxyaml_syntax::ParsedFile;
use serde_json::Value;

use crate::outgoing::ClientContent;
use crate::session::Session;

/// The schemas for a file and whether its path matches a Kubernetes association.
pub(crate) struct FileResolution {
    /// The schema of each document and whether the document is Kubernetes (`YAMLDocument.isKubernetes`).
    pub(crate) documents: Vec<Option<(Resolved, bool)>>,
    pub(crate) kubernetes: bool,
}

struct SchemaConfiguration {
    associations: Associations,
    service: SchemaService,
    catalog: Arc<[CatalogEntry]>,
}

impl SchemaConfiguration {
    fn new(
        settings: &Settings,
        workspace: &Workspace,
        content: &Arc<ClientContent>,
        client_associations: &Value,
        http: Arc<Http>,
        catalog: Arc<[CatalogEntry]>,
        previous: Option<&Self>,
    ) -> Arc<Self> {
        let client = ClientAssociation::registrations(client_associations, settings, workspace);
        let associations = Associations::from_configuration(settings, workspace, &client, &catalog);
        let loader = Loader::new(Some(Arc::clone(content) as _), http).with_registrations(
            client,
            &catalog,
            previous.map(|previous| previous.service.loader()),
        );
        Arc::new(Self {
            associations,
            service: SchemaService::new(loader),
            catalog,
        })
    }
}

/// A single settings application. A catalog worker can publish only to the application that started it.
pub(crate) struct SchemaState {
    configuration: RwLock<Arc<SchemaConfiguration>>,
    crd_catalog: Option<String>,
}

fn http(settings: &Settings) -> Arc<Http> {
    Arc::new(Http::new(
        &HttpConfig {
            proxy: settings.http.proxy.clone(),
            strict_ssl: settings.http.proxy_strict_ssl,
        },
        Http::cache_dir(),
    ))
}

impl std::fmt::Debug for SchemaState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SchemaState").finish_non_exhaustive()
    }
}

impl SchemaState {
    pub(crate) fn new(
        settings: &Settings,
        workspace: &Workspace,
        content: &Arc<ClientContent>,
    ) -> Self {
        Self::with_configuration(
            settings,
            SchemaConfiguration::new(
                settings,
                workspace,
                content,
                &Value::Null,
                http(settings),
                Arc::default(),
                None,
            ),
        )
    }

    fn with_configuration(settings: &Settings, configuration: Arc<SchemaConfiguration>) -> Self {
        Self {
            configuration: RwLock::new(configuration),
            crd_catalog: settings
                .kubernetes_crd_store
                .enable
                .then(|| settings.kubernetes_crd_store.url.clone()),
        }
    }

    fn configuration(&self) -> Arc<SchemaConfiguration> {
        Arc::clone(
            &self
                .configuration
                .read()
                .unwrap_or_else(PoisonError::into_inner),
        )
    }

    /// `getSchemaForResource` for each YAML document of `file`: loaded and resolved on first use (blocks while it loads).
    pub(crate) fn resolve(&self, uri: &Uri, file: &ParsedFile) -> FileResolution {
        let configuration = self.configuration();
        let resource = uri.as_str();
        let kubernetes = configuration.associations.is_kubernetes_document(resource);
        let documents = file
            .documents
            .iter()
            .map(|document| {
                let association = configuration.service.associate(
                    &configuration.associations,
                    resource,
                    document,
                    self.crd_catalog.as_deref(),
                )?;
                let modeline_kubernetes =
                    schema_from_modeline(&document.header_comments).is_some_and(is_kubernetes);
                Some((
                    configuration.service.resolve(&association, resource),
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

impl Session {
    /// `setSchemaStoreSettingsIfNotSet`: until a first catalog is available, yls uses the prior associations.
    pub(crate) fn refresh_schemas(&mut self, fetch_catalog: bool) {
        let settings = Arc::clone(&self.settings);
        let content = self.outgoing.content();
        let http = http(&settings);
        let fetch_catalog = fetch_catalog && settings.schema_store.enable;
        let prior = self.schemas.configuration();
        let catalog = if fetch_catalog {
            Arc::clone(&prior.catalog)
        } else {
            Arc::default()
        };
        let configuration = if fetch_catalog && catalog.is_empty() {
            prior
        } else {
            SchemaConfiguration::new(
                &settings,
                &self.workspace,
                content,
                &self.client_associations,
                Arc::clone(&http),
                Arc::clone(&catalog),
                Some(&prior),
            )
        };
        self.schemas = Arc::new(SchemaState::with_configuration(&settings, configuration));

        // yls fetches the catalog only while none is set; disabling the store clears it
        if fetch_catalog && catalog.is_empty() {
            let state = Arc::downgrade(&self.schemas);
            let workspace = self.workspace.clone();
            let client_associations = Arc::clone(&self.client_associations);
            let content = Arc::downgrade(content);
            self.spawn(Box::new(move || {
                if state.strong_count() == 0 {
                    return;
                }
                let fetched = CatalogEntry::fetch(&http, &settings.schema_store.url);
                let (Some(state), Some(content)) = (state.upgrade(), content.upgrade()) else {
                    return;
                };
                let catalog = match fetched {
                    Some(entries) => Arc::from(entries),
                    None if !catalog.is_empty() => return,
                    None => catalog,
                };
                let configuration = SchemaConfiguration::new(
                    &settings,
                    &workspace,
                    &content,
                    &client_associations,
                    http,
                    catalog,
                    Some(&state.configuration()),
                );
                let previous = std::mem::replace(
                    &mut *state
                        .configuration
                        .write()
                        .unwrap_or_else(PoisonError::into_inner),
                    configuration,
                );
                drop(previous);
            }));
        }
    }
}
