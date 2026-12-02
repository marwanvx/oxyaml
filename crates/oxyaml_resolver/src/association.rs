//! Which schemas apply to a YAML document, including modelines and the precedence of registered globs.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use fancy_regex::Regex;
use oxyaml_schema::SchemaId;
use oxyaml_settings::Settings;
use oxyaml_syntax::YamlDocument;
use serde_json::json;

use crate::glob::FilePatternAssociation;
use crate::modeline::{dollar_schema, schema_from_modeline};
use crate::paths::{
    EMPTY_SCHEMA_URL, Workspace, check_schema_uri, encode_uri_component, is_kubernetes,
    is_relative_path, relative_to_absolute_path, resolve_schema_ref,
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
    /// The schema ids as yls writes them: normalized for registered schemas, as given for a modeline or `$schema`.
    pub schemas: Vec<String>,
    pub source: Source,
}

impl Association {
    /// `createCombinedSchema`: the schema's own id when one matched, else a schema with an `allOf` of all of them,
    /// named after the file. Returns the id (as yls writes it, for `schema.url`) and the text of a combined schema.
    #[must_use]
    pub fn root(&self, resource: &str) -> (String, Option<String>) {
        match self.schemas.as_slice() {
            [only] => (only.clone(), None),
            many => {
                let all_of: Vec<_> = many.iter().map(|id| json!({"$ref": id})).collect();
                (
                    format!(
                        "schemaservice://combinedSchema/{}",
                        encode_uri_component(resource)
                    ),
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
    pub uri: String,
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
    kubernetes: Vec<Regex>,
}

impl Associations {
    #[must_use]
    pub fn from_settings(settings: &Settings, workspace: &Workspace) -> Self {
        Self::from_configuration(settings, workspace, &[], &[])
    }

    /// `getAllSchemas`: registered schema ids in `filePatternAssociations` order.
    #[must_use]
    pub fn schema_ids(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(|entry| entry.id.as_str().to_owned())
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
            uri: EMPTY_SCHEMA_URL.to_owned(),
            file_match: settings.disable_schema_detection.clone(),
            priority: Priority::DETECTION_DISABLED,
        });
        let configured = settings.schemas.iter().map(|entry| {
            let mut uri = entry.uri.clone();
            if is_relative_path(&uri) {
                uri = relative_to_absolute_path(workspace, &uri);
            }
            Registration {
                uri: check_schema_uri(workspace, &uri, settings.kubernetes_version.as_deref()),
                file_match: entry.file_match.clone(),
                priority: Priority::SETTINGS,
            }
        });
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
        let id = SchemaId::new(&registration.uri);
        self.priorities
            .entry(id.clone())
            .and_modify(|priority| *priority = (*priority).max(registration.priority))
            .or_insert(registration.priority);
        if registration.priority != Priority::STORE && is_kubernetes(&registration.uri) {
            self.kubernetes.extend(
                registration
                    .file_match
                    .iter()
                    .filter_map(|pattern| simple_pattern(pattern)),
            );
        }
        if !registration.file_match.is_empty() {
            self.entries.push(Entry { globs: globs(), id });
        }
    }

    /// `isKubernetesAssociatedDocument`: the file matches the globs of a Kubernetes association.
    #[must_use]
    pub fn is_kubernetes_document(&self, resource: &str) -> bool {
        self.kubernetes
            .iter()
            .any(|pattern| pattern.is_match(resource).unwrap_or(false))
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
        substitute: impl FnMut(&SchemaId) -> Option<String>,
    ) -> Option<Association> {
        if let Some(reference) = schema_from_modeline(&document.header_comments) {
            if reference.trim().eq_ignore_ascii_case("none") {
                return None;
            }
            return Some(Association {
                schemas: vec![resolve_schema_ref(resource, reference)],
                source: Source::Modeline,
            });
        }
        if let Some(reference) = dollar_schema(document) {
            return Some(Association {
                schemas: vec![resolve_schema_ref(resource, &reference)],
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

    fn for_resource_with_candidates(
        &self,
        resource: &str,
        mut substitute: impl FnMut(&SchemaId) -> Option<String>,
    ) -> Option<Association> {
        let mut seen = HashSet::new();
        let candidates = self
            .entries
            .iter()
            .filter(|entry| entry.globs.matches(resource))
            .filter(|entry| seen.insert(&entry.id))
            .map(|entry| {
                let priority = self
                    .priorities
                    .get(&entry.id)
                    .copied()
                    .unwrap_or(Priority::NONE);
                let uri = substitute(&entry.id).unwrap_or_else(|| entry.id.as_str().to_owned());
                (priority, uri)
            });
        Self::highest_priority(candidates)
    }

    /// `highestPrioritySchemas`: a substituted URI inherits the original schema's priority.
    fn highest_priority(
        candidates: impl Iterator<Item = (Priority, String)>,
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

/// `new FilePatternAssociation(glob)` of `utils/filePatternAssociation.js`: `*` is `.*`, everything else literal,
/// and the pattern ends the text (but need not start it).
fn simple_pattern(glob: &str) -> Option<Regex> {
    let body: Vec<String> = glob
        .split('*')
        .map(fancy_regex::escape)
        .map(std::borrow::Cow::into_owned)
        .collect();
    Regex::new(&format!("{}$", body.join(".*"))).ok()
}
