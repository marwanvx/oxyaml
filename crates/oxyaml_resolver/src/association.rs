//! Which schemas apply to a file: `getSchemaCandidatesForResource` and `createCombinedSchema` of `yamlSchemaService.js`,
//! with the entries `settingsHandlers.js` registers from `yaml.schemas`.

use std::collections::HashSet;

use oxyaml_schema::SchemaId;
use oxyaml_settings::Settings;
use serde_json::json;

use crate::glob::FilePatternAssociation;
use crate::paths::{
    Workspace, check_schema_uri, encode_uri_component, is_relative_path, relative_to_absolute_path,
};

/// Where an association came from; the later association sources add their own variants.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    /// An entry of `yaml.schemas`.
    Settings,
}

/// The schemas that apply to one file.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Association {
    pub schemas: Vec<SchemaId>,
    pub source: Source,
}

impl Association {
    /// `createCombinedSchema`: the schema's own id when one matched, else a schema with an `allOf` of all of them,
    /// named after the file. Returns the id (as yls writes it, for `schema.url`) and the text of a combined schema.
    #[must_use]
    pub fn root(&self, resource: &str) -> (String, Option<String>) {
        match self.schemas.as_slice() {
            [only] => (only.as_str().to_owned(), None),
            many => {
                let all_of: Vec<_> = many.iter().map(|id| json!({"$ref": id.as_str()})).collect();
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

#[derive(Debug)]
struct Entry {
    globs: FilePatternAssociation,
    id: SchemaId,
}

/// The file pattern associations of a configuration.
#[derive(Debug, Default)]
pub struct Associations {
    entries: Vec<Entry>,
}

impl Associations {
    /// `updateConfiguration` and `registerExternalSchema` for `yaml.schemas`, in the client's key order. An entry
    /// without globs registers no association. shortcut: priorities (settings over store, `disableSchemaDetection`)
    /// and client associations come with the sources that need them.
    #[must_use]
    pub fn from_settings(settings: &Settings, workspace: &Workspace) -> Self {
        let entries = settings
            .schemas
            .iter()
            .filter(|entry| !entry.file_match.is_empty())
            .map(|entry| {
                let mut uri = entry.uri.clone();
                if is_relative_path(&uri) {
                    uri = relative_to_absolute_path(workspace, &uri);
                }
                let uri = check_schema_uri(workspace, &uri, settings.kubernetes_version.as_deref());
                Entry {
                    globs: FilePatternAssociation::new(&entry.file_match),
                    id: SchemaId::new(&uri),
                }
            })
            .collect();
        Self { entries }
    }

    /// The schemas for `resource`, the file's URI as the client sent it; `None` when no pattern matches.
    #[must_use]
    pub fn for_resource(&self, resource: &str) -> Option<Association> {
        let mut seen = HashSet::new();
        let schemas: Vec<SchemaId> = self
            .entries
            .iter()
            .filter(|entry| entry.globs.matches(resource))
            .filter(|entry| seen.insert(entry.id.clone()))
            .map(|entry| entry.id.clone())
            .collect();
        (!schemas.is_empty()).then_some(Association {
            schemas,
            source: Source::Settings,
        })
    }
}
