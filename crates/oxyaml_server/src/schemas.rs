//! The schema side of a session: which schemas apply to a file and the cache of resolved schemas.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, PoisonError, RwLock};

use gen_lsp_types::Uri;
use oxyaml_resolver::{
    Associations, CatalogEntry, ClientAssociation, ContentClient, CustomSchemaProvider, Http,
    HttpConfig, Loader, Resolved, SchemaService, Workspace, is_kubernetes, schema_from_modeline,
};
use oxyaml_settings::Settings;
use oxyaml_syntax::ParsedFile;
use serde_json::Map;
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
        let content_client: Arc<dyn ContentClient> = content.clone();
        let custom_provider: Arc<dyn CustomSchemaProvider> = content.clone();
        let loader = Loader::new(Some(content_client), http).with_registrations(
            client,
            &catalog,
            previous.map(|previous| previous.service.loader()),
        );
        Arc::new(Self {
            associations,
            service: SchemaService::new(loader).with_custom_schema_provider(custom_provider),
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

    /// `getSchemas`: describe schemas that `getSchemaIdsForResource` selected for each YAML document.
    pub(crate) fn schemas_for_file(&self, uri: &Uri, file: &ParsedFile) -> Vec<Value> {
        let configuration = self.configuration();
        schema_descriptions_for_file(&configuration, uri, file, self.crd_catalog.as_deref())
            .into_iter()
            .map(|(_, description)| description)
            .collect()
    }

    /// `getAllSchemas`: the current file's schemas precede registered schemas.
    pub(crate) fn all_schemas_for_file(&self, uri: &Uri, file: &ParsedFile) -> Vec<Value> {
        let configuration = self.configuration();
        let file_schemas =
            schema_descriptions_for_file(&configuration, uri, file, self.crd_catalog.as_deref());
        let used: HashSet<String> = file_schemas
            .iter()
            .map(|(schema, _)| schema.as_str())
            .map(str::to_owned)
            .collect();
        let mut result: Vec<Value> = file_schemas
            .into_iter()
            .map(|(_, mut item)| {
                if let Value::Object(fields) = &mut item {
                    fields.insert("fromStore".to_owned(), Value::Bool(false));
                    fields.insert("usedForCurrentFile".to_owned(), Value::Bool(true));
                }
                item
            })
            .collect();
        result.extend(
            registered_schemas(&configuration)
                .into_iter()
                .filter(|schema| !used.contains(schema))
                .map(|schema| registered_schema_description(&configuration, &schema)),
        );
        result
    }

    /// `YAMLSchemaService.getAllSchemas`: known schemas in file-pattern registration order.
    pub(crate) fn all_registered_schemas(&self) -> Vec<Value> {
        let configuration = self.configuration();
        registered_schemas(&configuration)
            .into_iter()
            .map(|schema| registered_schema_description(&configuration, &schema))
            .collect()
    }

    /// `modifySchemaContent`, `deleteSchemaContent`, and `deleteSchemasWhole` update the shared schema source.
    pub(crate) fn modify_schema(&self, params: &Value) {
        let params = match params.as_array().map(Vec::as_slice) {
            Some([value]) => value,
            _ => params,
        };
        let configuration = self.configuration();
        let action = match &params["action"] {
            Value::Number(action) => action.as_i64(),
            Value::String(action) => Some(match action.as_str() {
                "delete" => 0,
                "add" => 1,
                "deleteAll" => 2,
                _ => -1,
            }),
            _ => None,
        };
        match action {
            Some(2) => {
                for schema in params["schemas"].as_array().into_iter().flatten() {
                    if let Some(uri) = schema.as_str() {
                        configuration
                            .service
                            .loader()
                            .delete_schema(&oxyaml_resolver::SchemaId::new(uri));
                    }
                }
                configuration.service.clear();
            }
            Some(0 | 1) => {
                let Some(uri) = params["schema"].as_str() else {
                    return;
                };
                let id = oxyaml_resolver::SchemaId::new(uri);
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
                        (Some(1), Value::Object(properties)) => {
                            properties.insert(key.to_owned(), params["content"].clone());
                        }
                        (Some(0), Value::Object(properties)) => {
                            properties.remove(key);
                        }
                        (Some(1), Value::Array(items)) => {
                            if let Ok(index) = key.parse::<usize>() {
                                if index < items.len() {
                                    items[index] = params["content"].clone();
                                } else if index == items.len() {
                                    items.push(params["content"].clone());
                                }
                            }
                        }
                        (Some(0), Value::Array(items)) => {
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
            _ => {}
        }
    }
}

fn schema_descriptions_for_file(
    configuration: &SchemaConfiguration,
    uri: &Uri,
    file: &ParsedFile,
    crd_catalog: Option<&str>,
) -> Vec<(String, Value)> {
    let resource = uri.as_str();
    let mut positions = HashMap::new();
    let mut descriptions = Vec::new();
    for document in &file.documents {
        let Some(association) = configuration.service.associate_for_selection(
            &configuration.associations,
            resource,
            document,
            crd_catalog,
        ) else {
            continue;
        };
        for schema in association.schemas {
            if schema == oxyaml_resolver::paths::EMPTY_SCHEMA_URL {
                continue;
            }
            // `JSONSchemaSelection.getSchemasForFile` requests a description once per document before Map.set
            // collapses repeated URIs into one entry.
            let description = schema_description(configuration, &schema, true);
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

fn registered_schemas(configuration: &SchemaConfiguration) -> Vec<String> {
    let mut seen = HashSet::new();
    configuration
        .associations
        .schema_ids()
        .into_iter()
        .filter(|schema| schema != oxyaml_resolver::paths::EMPTY_SCHEMA_URL)
        .filter(|schema| seen.insert(schema.clone()))
        .collect()
}

fn registered_schema_description(configuration: &SchemaConfiguration, uri: &str) -> Value {
    let description = configuration.service.describe_schema(uri, false);
    let mut item = Map::new();
    item.insert("uri".to_owned(), Value::String(uri.to_owned()));
    item.insert("fromStore".to_owned(), Value::Bool(description.from_store));
    item.insert("usedForCurrentFile".to_owned(), Value::Bool(false));
    optional_field(&mut item, "name", description.name);
    optional_field(&mut item, "description", description.description);
    optional_field(&mut item, "versions", description.versions);
    Value::Object(item)
}

fn schema_description(configuration: &SchemaConfiguration, uri: &str, load_content: bool) -> Value {
    let description = configuration.service.describe_schema(uri, load_content);
    let mut item = Map::new();
    item.insert("uri".to_owned(), Value::String(uri.to_owned()));
    optional_field(&mut item, "name", description.name);
    optional_field(&mut item, "description", description.description);
    optional_field(&mut item, "versions", description.versions);
    Value::Object(item)
}

fn optional_field(fields: &mut Map<String, Value>, name: &str, value: Option<Value>) {
    if let Some(value) = value {
        fields.insert(name.to_owned(), value);
    }
}

fn schema_section_mut<'a>(schema: &'a mut Value, path: &str) -> Option<&'a mut Value> {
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
