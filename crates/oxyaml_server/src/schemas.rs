//! The schema side of a session: which schemas apply to a file and the cache of resolved schemas.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, PoisonError, RwLock};

use gen_lsp_types::{DidChangeWatchedFilesParams, LspNotificationMethod, Uri};
use oxyaml_resolver::{
    AssociateAttempt, Associations, CatalogEntry, ClientAssociation, ContentClient, CrdCatalog,
    FetchTask, Http, Loader, LocalCrds, Registration, ResolveAttempt, Resolved, SchemaDescription,
    SchemaId, SchemaService, SchemaUri, Waiter, Workspace, is_kubernetes, schema_from_modeline,
};
use oxyaml_settings::Settings;
use oxyaml_syntax::ParsedFile;
use serde::Deserialize;
use serde_json::Map;
use serde_json::Value;

use crate::outgoing::ClientContent;
use crate::schema_protocol::{SchemaAction, positional_param};
use crate::session::{InternalEvent, Session};

/// The schemas for a file and whether its path matches a Kubernetes association.
pub(crate) struct FileResolution {
    /// The schema of each document and whether the document is Kubernetes (`YAMLDocument.isKubernetes`).
    pub(crate) documents: Vec<Option<(Resolved, bool)>>,
    pub(crate) kubernetes: bool,
}

/// Non-blocking resolution attempt for push diagnostics.
pub(crate) enum ResolutionAttempt {
    Ready(FileResolution),
    Pending {
        configuration: Arc<SchemaConfiguration>,
        tasks: Vec<FetchTask>,
    },
}

/// Snapshot of `languageSettings.schemas` (`settingsHandlers.ts`) for `workspace/codeLens/refresh`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct SchemaSettingsSnapshot {
    disable_schema_detection: Vec<String>,
    client: Vec<(Registration, Option<Value>)>,
    configured: Vec<Registration>,
    catalog: Option<usize>,
}

pub(crate) struct SchemaConfiguration {
    associations: Associations,
    pub(crate) service: SchemaService,
    catalog: Arc<[CatalogEntry]>,
    crd_catalog: Option<CrdCatalog>,
}

impl SchemaConfiguration {
    fn new(
        settings: &Settings,
        workspace: &Workspace,
        content: Option<&Arc<ClientContent>>,
        client_associations: &Value,
        http: Arc<Http>,
        catalog: Arc<[CatalogEntry]>,
        previous: Option<&Self>,
    ) -> (Arc<Self>, Vec<String>) {
        let client = ClientAssociation::registrations(client_associations, settings, workspace);
        let associations = Associations::from_configuration(settings, workspace, &client, &catalog);
        let local_crds = LocalCrds::load(&settings.kubernetes_crds, workspace);
        let remote_url = settings
            .kubernetes_crd_store
            .enable
            .then(|| settings.kubernetes_crd_store.url.clone());
        let crd_catalog = (remote_url.is_some() || !local_crds.schemas.is_empty())
            .then(|| CrdCatalog::with_local(remote_url, &local_crds.schemas));
        let content_client: Option<Arc<dyn ContentClient>> =
            content.cloned().map(|client| client as _);
        let loader = Loader::new(content_client, http)
            .with_registrations(
                client,
                &catalog,
                previous.map(|previous| previous.service.loader()),
            )
            .with_local_crds(local_crds.schemas);
        let service = SchemaService::new(loader);
        let service = match content {
            Some(client) => service.with_custom_schema_provider(client.clone()),
            None => service,
        };
        (
            Arc::new(Self {
                associations,
                service,
                catalog,
                crd_catalog,
            }),
            local_crds.warnings,
        )
    }
}

/// A single settings application. A catalog worker can publish only to the application that started it.
pub(crate) struct SchemaState {
    configuration: RwLock<Arc<SchemaConfiguration>>,
}

fn http(settings: &Settings) -> Arc<Http> {
    Arc::new(Http::new(&settings.http, Http::cache_dir()))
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
        let (configuration, _warnings) = SchemaConfiguration::new(
            settings,
            workspace,
            Some(content),
            &Value::Null,
            http(settings),
            Arc::default(),
            None,
        );
        Self::with_configuration(configuration)
    }

    pub(crate) fn for_batch(settings: &Settings, workspace: &Workspace) -> (Self, Vec<String>) {
        let http = Arc::new(Http::for_batch(&settings.http, Http::cache_dir()));
        let catalog = if settings.validation_enabled() && settings.schema_store.enable {
            CatalogEntry::fetch(&http, &settings.schema_store.url)
                .unwrap_or_default()
                .into()
        } else {
            Arc::default()
        };
        let (configuration, warnings) =
            SchemaConfiguration::new(settings, workspace, None, &Value::Null, http, catalog, None);
        (Self::with_configuration(configuration), warnings)
    }

    fn with_configuration(configuration: Arc<SchemaConfiguration>) -> Self {
        Self {
            configuration: RwLock::new(configuration),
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

    pub(crate) fn is_configuration(&self, other: &Arc<SchemaConfiguration>) -> bool {
        Arc::ptr_eq(&self.configuration(), other)
    }

    pub(crate) fn reset_schema(&self, id: &SchemaId) -> bool {
        self.configuration().service.reset_schema(id)
    }

    pub(crate) fn has_custom_schema_provider(&self) -> bool {
        self.configuration().service.has_custom_schema_provider()
    }

    pub(crate) fn catalog_non_empty(&self) -> bool {
        !self.configuration().catalog.is_empty()
    }

    pub(crate) fn schema_settings_snapshot(
        &self,
        settings: &Settings,
        workspace: &Workspace,
        client_associations: &Value,
    ) -> SchemaSettingsSnapshot {
        let catalog = Arc::clone(&self.configuration().catalog);
        let client = ClientAssociation::registrations(client_associations, settings, workspace)
            .into_iter()
            .map(|entry| (entry.registration, entry.schema))
            .collect();
        SchemaSettingsSnapshot {
            disable_schema_detection: settings.disable_schema_detection.clone(),
            client,
            configured: Associations::configured_registrations(settings, workspace),
            catalog: (settings.schema_store.enable && !catalog.is_empty())
                .then(|| Arc::as_ptr(&catalog).addr()),
        }
    }

    /// Blocking schema resolution for a single document (e.g. `textDocument/hover`).
    pub(crate) fn resolve_document(
        &self,
        uri: &Uri,
        document: &oxyaml_syntax::YamlDocument,
    ) -> Option<Resolved> {
        let configuration = self.configuration();
        let resource = uri.as_str();
        let association = configuration.service.associate(
            &configuration.associations,
            resource,
            document,
            configuration.crd_catalog.as_ref(),
        )?;
        Some(configuration.service.resolve(&association, resource))
    }

    pub(crate) fn is_kubernetes_document(&self, resource: &str) -> bool {
        self.configuration()
            .associations
            .is_kubernetes_document(resource)
    }

    /// Blocking schema resolution for pull diagnostics (`textDocument/diagnostic`).
    pub(crate) fn resolve(&self, uri: &Uri, file: &ParsedFile) -> FileResolution {
        let configuration = self.configuration();
        let resource = uri.as_str();
        let kubernetes = configuration.associations.is_kubernetes_document(resource);
        let associations = configuration.associations.matching_resource(resource);
        let documents = file
            .documents
            .iter()
            .map(|document| {
                let association = configuration.service.associate_matched(
                    &associations,
                    document,
                    configuration.crd_catalog.as_ref(),
                )?;
                Some((
                    configuration.service.resolve(&association, resource),
                    is_document_kubernetes(document, kubernetes),
                ))
            })
            .collect();
        FileResolution {
            documents,
            kubernetes,
        }
    }

    /// Non-blocking schema resolution for push diagnostics: returns `Pending` when any schema needs fetching.
    pub(crate) fn try_resolve(
        &self,
        uri: &Uri,
        file: &ParsedFile,
        document_id: u64,
    ) -> ResolutionAttempt {
        let configuration = self.configuration();
        let resource = uri.as_str();
        let kubernetes = configuration.associations.is_kubernetes_document(resource);
        let waiter = Waiter {
            resource: resource.to_owned(),
            document_id,
        };
        let mut waiting = false;
        let associations = configuration.associations.matching_resource(resource);
        let mut tasks = Vec::new();
        let mut documents = Vec::with_capacity(file.documents.len());
        for document in &file.documents {
            match configuration.service.try_associate(
                &associations,
                document,
                configuration.crd_catalog.as_ref(),
                &waiter,
            ) {
                AssociateAttempt::Pending(pending) => {
                    waiting = true;
                    tasks.extend(pending);
                }
                AssociateAttempt::Ready(None) => {
                    if !waiting {
                        documents.push(None);
                    }
                }
                AssociateAttempt::Ready(Some(association)) => {
                    match configuration
                        .service
                        .try_resolve(&association, resource, &waiter)
                    {
                        ResolveAttempt::Ready(resolved) => {
                            if !waiting {
                                documents.push(Some((
                                    resolved,
                                    is_document_kubernetes(document, kubernetes),
                                )));
                            }
                        }
                        ResolveAttempt::Pending(task) => {
                            waiting = true;
                            if let Some(task) = task {
                                tasks.push(task);
                            }
                        }
                    }
                }
            }
        }
        if waiting {
            ResolutionAttempt::Pending {
                configuration,
                tasks,
            }
        } else {
            ResolutionAttempt::Ready(FileResolution {
                documents,
                kubernetes,
            })
        }
    }

    /// `getSchemas`: describe schemas that `getSchemaIdsForResource` selected for each YAML document.
    pub(crate) fn schemas_for_file(&self, uri: &Uri, file: &ParsedFile) -> Vec<Value> {
        let configuration = self.configuration();
        schema_descriptions_for_file(&configuration, uri, file)
            .into_iter()
            .map(|(uri, description)| schema_description(&uri, description, None))
            .collect()
    }

    /// `getAllSchemas`: the current file's schemas precede registered schemas.
    pub(crate) fn all_schemas_for_file(&self, uri: &Uri, file: &ParsedFile) -> Vec<Value> {
        let configuration = self.configuration();
        let file_schemas = schema_descriptions_for_file(&configuration, uri, file);
        let used: HashSet<_> = file_schemas.iter().map(|(uri, _)| uri.as_str()).collect();
        let registered: Vec<_> = configuration
            .associations
            .schema_ids()
            .filter(|uri| !used.contains(uri.as_str()))
            .collect();
        file_schemas
            .into_iter()
            .map(|(uri, description)| schema_description(&uri, description, Some(true)))
            .chain(
                registered
                    .into_iter()
                    .map(|uri| registered_schema_description(&configuration, uri)),
            )
            .collect()
    }

    /// `YAMLSchemaService.getAllSchemas`: known schemas in file-pattern registration order.
    pub(crate) fn all_registered_schemas(&self) -> Vec<Value> {
        let configuration = self.configuration();
        configuration
            .associations
            .schema_ids()
            .map(|schema| registered_schema_description(&configuration, schema))
            .collect()
    }

    /// `modifySchemaContent`, `deleteSchemaContent`, and `deleteSchemasWhole` update the shared schema source.
    pub(crate) fn modify_schema(&self, params: &Value) {
        let params = positional_param(params);
        let Some(action) = SchemaAction::parse(&params["action"]) else {
            return;
        };
        let configuration = self.configuration();
        match action {
            SchemaAction::DeleteAll => {
                for uri in params["schemas"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    configuration
                        .service
                        .loader()
                        .delete_schema(&SchemaId::new(uri));
                }
                configuration.service.clear();
            }
            SchemaAction::Add | SchemaAction::Delete => {
                let Some(uri) = params["schema"].as_str() else {
                    return;
                };
                let id = SchemaId::new(uri);
                let mut schema = configuration
                    .service
                    .loader()
                    .schema_value(&id)
                    .unwrap_or_else(|_| Value::Object(Map::new()));
                if let Some(section) =
                    schema_section_mut(&mut schema, params["path"].as_str().unwrap_or(""))
                    && let Some(key) = params["key"].as_str()
                {
                    match (action, section) {
                        (SchemaAction::Add, Value::Object(properties)) => {
                            properties.insert(key.to_owned(), params["content"].clone());
                        }
                        (SchemaAction::Delete, Value::Object(properties)) => {
                            properties.remove(key);
                        }
                        (SchemaAction::Add, Value::Array(items)) => {
                            // shortcut: arrays only replace or append, support sparse edits when a schema client sends one.
                            if let Ok(index) = key.parse::<usize>() {
                                if index < items.len() {
                                    items[index] = params["content"].clone();
                                } else if index == items.len() {
                                    items.push(params["content"].clone());
                                }
                            }
                        }
                        (SchemaAction::Delete, Value::Array(items)) => {
                            if let Ok(index) = key.parse::<usize>()
                                && let Some(item) = items.get_mut(index)
                            {
                                *item = Value::Null;
                            }
                        }
                        _ => {}
                    }
                }
                configuration.service.loader().save_schema(id, schema);
                configuration.service.clear();
            }
        }
    }
}

fn is_document_kubernetes(document: &oxyaml_syntax::YamlDocument, file_kubernetes: bool) -> bool {
    file_kubernetes || schema_from_modeline(&document.header_comments).is_some_and(is_kubernetes)
}

fn schema_descriptions_for_file(
    configuration: &SchemaConfiguration,
    uri: &Uri,
    file: &ParsedFile,
) -> Vec<(SchemaUri, SchemaDescription)> {
    let resource = uri.as_str();
    let mut positions = HashMap::new();
    let mut descriptions = Vec::new();
    for document in &file.documents {
        let Some(association) = configuration.service.associate(
            &configuration.associations,
            resource,
            document,
            configuration.crd_catalog.as_ref(),
        ) else {
            continue;
        };
        for schema in association.schemas {
            if schema.is_detection_disabled() {
                continue;
            }
            // `JSONSchemaSelection.getSchemasForFile` requests a description once per document before Map.set
            // collapses repeated URIs into one entry.
            let description = configuration.service.describe_schema(&schema, true);
            if let Some(position) = positions.get(&schema).copied() {
                descriptions[position] = (schema, description);
            } else {
                positions.insert(schema.clone(), descriptions.len());
                descriptions.push((schema, description));
            }
        }
    }
    descriptions
}

fn registered_schema_description(configuration: &SchemaConfiguration, id: &SchemaId) -> Value {
    let uri = SchemaUri::new(id.as_str());
    schema_description(
        &uri,
        configuration.service.describe_schema(&uri, false),
        Some(false),
    )
}

fn schema_description(
    uri: &SchemaUri,
    description: SchemaDescription,
    used_for_file: Option<bool>,
) -> Value {
    let mut item = Map::new();
    item.insert("uri".to_owned(), Value::String(uri.as_str().to_owned()));
    if used_for_file == Some(false) {
        item.insert("fromStore".to_owned(), Value::Bool(description.from_store));
        item.insert("usedForCurrentFile".to_owned(), Value::Bool(false));
    }
    item.extend(
        [
            ("name", description.name),
            ("description", description.description),
            ("versions", description.versions),
        ]
        .into_iter()
        .filter_map(|(name, value)| Some((name.to_owned(), value?))),
    );
    if used_for_file == Some(true) {
        item.insert("fromStore".to_owned(), Value::Bool(false));
        item.insert("usedForCurrentFile".to_owned(), Value::Bool(true));
    }
    Value::Object(item)
}

fn schema_section_mut<'a>(schema: &'a mut Value, path: &str) -> Option<&'a mut Value> {
    // shortcut: edit paths must already exist, create missing sections when a schema client relies on them.
    let mut section = schema;
    for token in path.split('/').filter(|token| !token.is_empty()) {
        section = match section {
            Value::Object(properties) => properties.get_mut(token)?,
            Value::Array(items) => items.get_mut(token.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(section)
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
        let (configuration, warnings) = if fetch_catalog && catalog.is_empty() {
            (prior, Vec::new())
        } else {
            SchemaConfiguration::new(
                &settings,
                &self.workspace,
                Some(content),
                &self.client_associations,
                Arc::clone(&http),
                Arc::clone(&catalog),
                Some(&prior),
            )
        };
        if self.internal_sender().is_some() {
            for warning in warnings {
                tracing::warn!("{warning}");
            }
        }
        self.schemas = Arc::new(SchemaState::with_configuration(configuration));

        // yls fetches the catalog only while none is set; disabling the store clears it
        if fetch_catalog && catalog.is_empty() {
            let state = Arc::downgrade(&self.schemas);
            let workspace = self.workspace.clone();
            let client_associations = Arc::clone(&self.client_associations);
            let content = Arc::downgrade(content);
            let internal = self.internal_sender();
            self.spawn_fetch(Box::new(move || {
                if state.strong_count() == 0 {
                    return;
                }
                let fetched = CatalogEntry::fetch(&http, &settings.schema_store.url);
                let (Some(state), Some(content)) = (state.upgrade(), content.upgrade()) else {
                    return;
                };
                let catalog = match fetched {
                    Some(entries) => Arc::from(entries),
                    None => catalog,
                };
                let (configuration, warnings) = SchemaConfiguration::new(
                    &settings,
                    &workspace,
                    Some(&content),
                    &client_associations,
                    http,
                    catalog,
                    Some(&state.configuration()),
                );
                for warning in warnings {
                    tracing::warn!("{warning}");
                }
                let previous = std::mem::replace(
                    &mut *state
                        .configuration
                        .write()
                        .unwrap_or_else(PoisonError::into_inner),
                    configuration,
                );
                drop(previous);
                if let Some(internal) = internal {
                    let _ = internal.send(InternalEvent::CatalogLoaded {
                        state: Arc::downgrade(&state),
                    });
                }
            }));
        }
    }
}

/// `watchedFilesHandler` (`languageHandlers.js`): clear changed schemas and revalidate open documents.
pub(crate) fn did_change_watched_files(session: &mut Session, params: &Value) {
    let Ok(params) = DidChangeWatchedFilesParams::deserialize(params) else {
        tracing::error!(
            method = LspNotificationMethod::WorkspaceDidChangeWatchedFiles.as_str(),
            "invalid notification params"
        );
        return;
    };
    let mut has_changes = false;
    for event in &params.changes {
        if session
            .schemas
            .reset_schema(&SchemaId::new(event.uri.as_str()))
        {
            has_changes = true;
        }
    }
    if has_changes {
        crate::diagnostics::revalidate_all(session);
    }
}
