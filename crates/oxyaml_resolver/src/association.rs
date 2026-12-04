//! Which schemas apply to a YAML document, including modelines and the precedence of registered globs.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use oxyaml_schema::SchemaId;
use oxyaml_settings::Settings;
use oxyaml_syntax::YamlDocument;
use serde_json::json;

use crate::glob::{FilePatternAssociation, SimplePatterns};
use crate::modeline::{dollar_schema, schema_from_modeline};
use crate::paths::{
    EMPTY_SCHEMA_URL, SchemaUri, Workspace, configured_schema_uri, encode_uri_component,
    is_kubernetes, resolve_schema_ref,
};
use crate::sources::{CatalogEntry, ClientAssociation};

/// Where an association came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    /// An entry of `yaml.schemas` (or of `yaml.disableSchemaDetection`).
    Settings,
    /// A `SchemaStore` catalog entry.
    Store,
    /// A `json/schemaAssociations` entry.
    Client,
    /// A URI returned by the client's `custom/schema/request` callback.
    CustomProvider,
    /// A `# yaml-language-server: $schema=` comment above the document.
    Modeline,
    /// A top-level `$schema` property.
    Inline,
}

/// `SchemaPriority` (`yamlLanguageService.js`); a higher one wins, `NONE` is what an unregistered schema has.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Priority(pub u8);

impl Priority {
    pub const NONE: Self = Self(0);
    pub const STORE: Self = Self(1);
    pub const CLIENT: Self = Self(2);
    pub const SETTINGS: Self = Self(3);
    pub const DETECTION_DISABLED: Self = Self(4);
}

/// The schemas that apply to one YAML document.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Association {
    pub schemas: Vec<SchemaUri>,
    pub source: Source,
}

impl Association {
    /// `createCombinedSchema` (`yamlSchemaService.js`) names a combined schema after its document.
    #[must_use]
    pub(crate) fn root(&self, resource: &str) -> (SchemaUri, Option<String>) {
        match self.schemas.as_slice() {
            [only] => (only.clone(), None),
            many => {
                let all_of: Vec<_> = many
                    .iter()
                    .map(|uri| json!({"$ref": uri.as_str()}))
                    .collect();
                (
                    SchemaUri::new(format!(
                        "schemaservice://combinedSchema/{}",
                        encode_uri_component(resource)
                    )),
                    Some(json!({"allOf": all_of}).to_string()),
                )
            }
        }
    }
}

/// One call of `configure`'s `registerExternalSchema`: a schema URL (already through `checkSchemaURI`), its globs and
/// its priority.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Registration {
    pub uri: SchemaUri,
    pub file_match: Vec<String>,
    pub priority: Priority,
}

#[derive(Debug)]
struct Entry {
    globs: Arc<FilePatternAssociation>,
    id: SchemaId,
}

/// The file pattern associations of a configuration.
#[derive(Debug, Default)]
pub struct Associations {
    entries: Vec<Entry>,
    priorities: HashMap<SchemaId, Priority>,
    /// `specificValidatorPaths`: the globs of the Kubernetes associations.
    kubernetes: SimplePatterns,
    /// The entries whose globs matched the last resource: every document of a file asks for the same ones.
    matched: Mutex<Option<(String, Arc<[usize]>)>>,
}

impl Associations {
    #[must_use]
    pub fn from_settings(settings: &Settings, workspace: &Workspace) -> Self {
        Self::from_configuration(settings, workspace, &[], &[])
    }

    /// `getAllSchemas`: registered schema ids in `filePatternAssociations` order.
    pub fn schema_ids(&self) -> impl Iterator<Item = &SchemaId> {
        let mut seen = HashSet::new();
        self.entries
            .iter()
            .map(|entry| &entry.id)
            .filter(|id| id.as_str() != EMPTY_SCHEMA_URL)
            .filter(move |id| seen.insert(*id))
    }

    /// Configured `yaml.schemas` entries after URI resolution (`configureSchemas`).
    #[must_use]
    pub fn configured_registrations(
        settings: &Settings,
        workspace: &Workspace,
    ) -> Vec<Registration> {
        settings
            .schemas
            .iter()
            .map(|entry| Registration {
                uri: configured_schema_uri(
                    workspace,
                    &entry.uri,
                    settings.kubernetes_version.as_deref(),
                    Source::Settings,
                ),
                file_match: entry.file_match.clone(),
                priority: Priority::SETTINGS,
            })
            .collect()
    }

    /// `updateConfiguration`: detection exclusions, client associations, settings and then the catalog.
    #[must_use]
    pub fn from_configuration(
        settings: &Settings,
        workspace: &Workspace,
        client: &[ClientAssociation],
        catalog: &[CatalogEntry],
    ) -> Self {
        let disabled = (!settings.disable_schema_detection.is_empty()).then(|| Registration {
            uri: SchemaUri::new(EMPTY_SCHEMA_URL),
            file_match: settings.disable_schema_detection.clone(),
            priority: Priority::DETECTION_DISABLED,
        });
        let configured = Self::configured_registrations(settings, workspace);
        let mut associations = Self::new(
            disabled
                .into_iter()
                .chain(client.iter().map(|entry| entry.registration.clone()))
                .chain(configured),
        );
        for entry in catalog {
            associations.register(&entry.registration, || Arc::clone(&entry.globs));
        }
        associations
    }

    /// `configure`: every registration sets its schema's priority; one with globs also adds an association. An entry
    /// whose schema is a Kubernetes one makes its globs Kubernetes paths (`configureSchemas`).
    #[must_use]
    pub fn new(registrations: impl IntoIterator<Item = Registration>) -> Self {
        let mut associations = Self::default();
        for registration in registrations {
            associations.register(&registration, || {
                Arc::new(FilePatternAssociation::new(&registration.file_match))
            });
        }
        associations
    }

    fn register(
        &mut self,
        registration: &Registration,
        globs: impl FnOnce() -> Arc<FilePatternAssociation>,
    ) {
        let id = registration.uri.id();
        self.priorities
            .entry(id.clone())
            .and_modify(|priority| *priority = (*priority).max(registration.priority))
            .or_insert(registration.priority);
        if registration.priority != Priority::STORE && is_kubernetes(registration.uri.as_str()) {
            self.kubernetes.extend(&registration.file_match);
        }
        if !registration.file_match.is_empty() {
            *self
                .matched
                .get_mut()
                .unwrap_or_else(PoisonError::into_inner) = None;
            self.entries.push(Entry {
                globs: globs(),
                id: id.clone(),
            });
        }
    }

    /// `isKubernetesAssociatedDocument`: the file matches the globs of a Kubernetes association.
    #[must_use]
    pub fn is_kubernetes_document(&self, resource: &str) -> bool {
        self.kubernetes.matches(resource)
    }

    /// The schemas for one YAML document of the file `resource` (the URI as the client sent it): a modeline in the
    /// document's header comments (`none` switches the schema off), else a top-level `$schema`, else what the client's
    /// custom schema provider `custom` answers, else the globs.
    #[must_use]
    pub fn for_document(
        &self,
        resource: &str,
        document: &YamlDocument,
        custom: impl FnOnce() -> Option<Association>,
    ) -> Option<Association> {
        self.for_document_with_candidates(resource, document, custom, |_| None)
    }

    pub(crate) fn for_document_with_candidates(
        &self,
        resource: &str,
        document: &YamlDocument,
        custom: impl FnOnce() -> Option<Association>,
        substitute: impl FnMut(&SchemaId) -> Option<SchemaUri>,
    ) -> Option<Association> {
        if let Some(reference) = schema_from_modeline(&document.header_comments) {
            if reference.trim().eq_ignore_ascii_case("none") {
                return None;
            }
            return Some(Association {
                schemas: vec![SchemaUri::new(resolve_schema_ref(resource, reference))],
                source: Source::Modeline,
            });
        }
        if let Some(reference) = dollar_schema(document) {
            return Some(Association {
                schemas: vec![SchemaUri::new(resolve_schema_ref(resource, &reference))],
                source: Source::Inline,
            });
        }
        custom().or_else(|| self.for_resource_with_candidates(resource, substitute))
    }

    /// Schema URIs for a resource from its matching file patterns.
    #[must_use]
    pub fn for_resource(&self, resource: &str) -> Option<Association> {
        self.for_resource_with_candidates(resource, |_| None)
    }

    fn matching(&self, resource: &str) -> Arc<[usize]> {
        let mut last = self.matched.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((cached, found)) = last.as_ref()
            && cached == resource
        {
            return Arc::clone(found);
        }
        let found: Arc<[usize]> = (0..self.entries.len())
            .filter(|&at| self.entries[at].globs.matches(resource))
            .collect();
        *last = Some((resource.to_owned(), Arc::clone(&found)));
        found
    }

    fn for_resource_with_candidates(
        &self,
        resource: &str,
        mut substitute: impl FnMut(&SchemaId) -> Option<SchemaUri>,
    ) -> Option<Association> {
        let mut seen = HashSet::new();
        let matching = self.matching(resource);
        let candidates = matching
            .iter()
            .map(|&at| &self.entries[at])
            .filter(|entry| seen.insert(&entry.id))
            .map(|entry| {
                let priority = self
                    .priorities
                    .get(&entry.id)
                    .copied()
                    .unwrap_or(Priority::NONE);
                let uri =
                    substitute(&entry.id).unwrap_or_else(|| SchemaUri::new(entry.id.as_str()));
                (priority, uri)
            });
        Self::highest_priority(candidates)
    }

    /// `highestPrioritySchemas`: a substituted URI inherits the original schema's priority.
    fn highest_priority(
        candidates: impl Iterator<Item = (Priority, SchemaUri)>,
    ) -> Option<Association> {
        let mut schemas = Vec::new();
        let mut highest = Priority::NONE;
        for (priority, uri) in candidates {
            if priority > highest {
                schemas.clear();
                highest = priority;
            }
            if priority == highest {
                schemas.push(uri);
            }
        }
        (!schemas.is_empty()).then_some(Association {
            schemas,
            source: match highest {
                Priority::STORE => Source::Store,
                Priority::CLIENT => Source::Client,
                _ => Source::Settings,
            },
        })
    }
}
