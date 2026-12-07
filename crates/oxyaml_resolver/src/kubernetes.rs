//! Kubernetes schema selection by `GroupVersionKind`, including local CRD loading and
//! OpenAPI-to-JSON-Schema conversion ported from `datreeio/CRDs-catalog/Utilities/openapi2jsonschema.py`.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use fancy_regex::Regex;
use oxyaml_schema::{Schema, SchemaId, Val, parse_yaml_documents_json};
use oxyaml_syntax::{AstKind, YamlDocument};
use serde_json::{Map, Value};

use crate::glob::compile_anchored;
use crate::http::MAX_BODY;
use crate::paths::{SchemaUri, Workspace, crd_schema_uri, resolve_crd_entry};

const MAX_CRD_WALK_DEPTH: usize = 64;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct CrdKey {
    group: String,
    version: String,
    kind: String,
}

impl CrdKey {
    fn new(group: &str, version: &str, kind: &str) -> Self {
        Self {
            group: group.to_ascii_lowercase(),
            version: version.to_ascii_lowercase(),
            kind: kind.to_ascii_lowercase(),
        }
    }
}

/// One converted local CRD schema ready to register with the schema loader.
#[derive(Clone, Debug)]
pub struct LocalCrd {
    pub group: String,
    pub version: String,
    pub kind: String,
    pub uri: SchemaUri,
    pub schema: Value,
}

/// All local CRD schemas loaded from `yaml.kubernetesCRDs`, plus any read/parse warnings.
#[derive(Clone, Debug, Default)]
pub struct LocalCrds {
    pub schemas: Vec<LocalCrd>,
    pub warnings: Vec<String>,
}

impl LocalCrds {
    /// Discovers, reads, parses, and converts every CRD manifest matching `patterns`.
    #[must_use]
    pub fn load(patterns: &[String], workspace: &Workspace) -> Self {
        if patterns.is_empty() {
            return Self::default();
        }
        let mut warnings = Vec::new();
        let exclusions = compile_exclusions(patterns, workspace, &mut warnings);
        let files = collect_crd_files(patterns, workspace, &exclusions, &mut warnings);
        let mut schemas = Vec::new();
        for path in files {
            match read_crd_file(&path) {
                Ok(content) => match extract_crds_from_yaml(&path, &content) {
                    Ok(extracted) => schemas.extend(extracted),
                    Err(error) => {
                        warnings.push(format!(
                            "failed to parse CRD file '{}': {error}",
                            path.display()
                        ));
                    }
                },
                Err(error) => {
                    warnings.push(format!(
                        "failed to read CRD file '{}': {error}",
                        path.display()
                    ));
                }
            }
        }
        Self { schemas, warnings }
    }
}

/// Kubernetes schema selector combining bundled built-in types, local CRDs, and the remote CRD catalog.
#[derive(Default)]
pub struct CrdCatalog {
    remote_url: Option<String>,
    local: HashMap<CrdKey, SchemaUri>,
}

impl CrdCatalog {
    /// Creates a catalog backed only by the remote `yaml.kubernetesCRDStore.url`.
    #[must_use]
    pub fn new(base: String) -> Self {
        Self {
            remote_url: Some(base),
            local: HashMap::new(),
        }
    }

    /// Creates a catalog combining an optional remote catalog URL with loaded local CRDs.
    #[must_use]
    pub fn with_local(remote_url: Option<String>, local: &[LocalCrd]) -> Self {
        let mut map = HashMap::with_capacity(local.len());
        for crd in local {
            map.insert(
                CrdKey::new(&crd.group, &crd.version, &crd.kind),
                crd.uri.clone(),
            );
        }
        Self {
            remote_url,
            local: map,
        }
    }

    /// Returns `true` when neither a remote catalog nor any local CRDs are configured.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.remote_url.is_none() && self.local.is_empty()
    }

    /// Looks up a matching local CRD without loading the remote Kubernetes `all.json` bundle.
    #[must_use]
    pub fn detect_local(&self, document: &YamlDocument) -> Option<SchemaUri> {
        if self.local.is_empty() {
            return None;
        }
        let (group, version, kind) = parse_gvk(document)?;
        self.local
            .get(&CrdKey::new(&group, &version, &kind))
            .cloned()
    }

    /// `autoDetectKubernetesSchema` (`k8sSchemaUtil.js`).
    pub(crate) fn detect(
        &self,
        document: &YamlDocument,
        schema: &Schema,
        schema_id: &SchemaId,
    ) -> Option<SchemaUri> {
        let (group, version, kind) = parse_gvk(document)?;
        let group_name = group
            .replacen(".k8s.io", "", 1)
            .replacen("rbac.authorization", "rbac", 1);
        let gvk = format!("{group_name}.{version}.{kind}").to_lowercase();
        let type_prefix = if group == "apiextensions.k8s.io" {
            "io.k8s.apiextensions-apiserver.pkg.apis"
        } else {
            "io.k8s.api"
        };
        if let Some(reference) = builtin(schema, &format!("{type_prefix}.{gvk}"))
            && let Some((base, _)) = schema_id.as_str().rsplit_once('/')
        {
            return Some(SchemaUri::new(format!("{base}/{reference}")));
        }
        if let Some(local) = self.local.get(&CrdKey::new(&group, &version, &kind)) {
            return Some(local.clone());
        }
        if matches!(group.as_str(), "core" | "apiextensions.k8s.io") {
            return None;
        }
        if [group.as_str(), kind.as_str()]
            .iter()
            .any(|part| part.contains("..") || part.contains(['?', '#']))
        {
            return None;
        }
        let base = self.remote_url.as_deref()?;
        let (group, version, kind) = (
            group.to_lowercase(),
            version.to_lowercase(),
            kind.to_lowercase(),
        );
        Some(SchemaUri::new(if gvk.contains("openshift.io") {
            // shortcut: OpenShift catalog version is pinned to 4.15, follow the next yls pin on an oracle upgrade.
            format!("{base}/openshift/v4.15-strict/{kind}_{group}_{version}.json")
        } else {
            format!("{base}/{group}/{kind}_{version}.json")
        }))
    }
}

/// Port of `additional_properties` from `datreeio/CRDs-catalog/Utilities/openapi2jsonschema.py`.
///
/// Recreates `kubectl` validation behaviour: adds `"additionalProperties": false` to schema
/// objects that declare `"properties"` unless `skip` is true or `"additionalProperties"` is
/// already set.
fn additional_properties(data: &mut Value, skip: bool) {
    let Some(obj) = data.as_object_mut() else {
        return;
    };
    if obj.contains_key("properties") && !skip && !obj.contains_key("additionalProperties") {
        obj.insert("additionalProperties".to_owned(), Value::Bool(false));
    }
    for (key, value) in obj.iter_mut() {
        // Skip fields named "properties" so they aren't treated as schemas.
        additional_properties(value, !skip && key == "properties");
    }
}

/// Port of `replace_int_or_string` from `datreeio/CRDs-catalog/Utilities/openapi2jsonschema.py`.
///
/// Replaces any nested object value containing `"format": "int-or-string"` with
/// `{"oneOf": [{"type": "string"}, {"type": "integer"}]}`.
fn replace_int_or_string(data: Value) -> Value {
    match data {
        Value::Object(map) => {
            let mut out = Map::with_capacity(map.len());
            for (k, v) in map {
                let new_v = match v {
                    Value::Object(ref inner)
                        if inner.get("format").and_then(Value::as_str) == Some("int-or-string") =>
                    {
                        serde_json::json!({
                            "oneOf": [
                                {"type": "string"},
                                {"type": "integer"}
                            ]
                        })
                    }
                    other => replace_int_or_string(other),
                };
                out.insert(k, new_v);
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.into_iter().map(replace_int_or_string).collect()),
        other => other,
    }
}

/// Converts a CRD `openAPIV3Schema` to JSON Schema using the `write_schema_file` pipeline from
/// `datreeio/CRDs-catalog/Utilities/openapi2jsonschema.py` (with `DENY_ROOT_ADDITIONAL_PROPERTIES` unset).
#[must_use]
pub fn convert_openapi_v3_schema(mut schema: Value) -> Value {
    additional_properties(&mut schema, true);
    replace_int_or_string(schema)
}

fn extract_crds_from_yaml(path: &Path, content: &str) -> Result<Vec<LocalCrd>, String> {
    let docs = parse_yaml_documents_json(content)?;
    let mut crd_objects = Vec::new();
    for doc in docs {
        let Some(obj) = doc.as_object() else {
            continue;
        };
        match obj.get("kind").and_then(Value::as_str) {
            Some("CustomResourceDefinition") => crd_objects.push(obj.clone()),
            Some("List") => {
                if let Some(items) = obj.get("items").and_then(Value::as_array) {
                    for item in items {
                        if let Some(item_obj) = item.as_object()
                            && item_obj.get("kind").and_then(Value::as_str)
                                == Some("CustomResourceDefinition")
                        {
                            crd_objects.push(item_obj.clone());
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let mut out = Vec::new();
    for crd in crd_objects {
        let Some(spec) = crd.get("spec").and_then(Value::as_object) else {
            continue;
        };
        let Some(group) = spec
            .get("group")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(kind) = spec
            .get("names")
            .and_then(|names| names.get("kind"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let top_validation = spec
            .get("validation")
            .and_then(|validation| validation.get("openAPIV3Schema"));

        if let Some(versions) = spec.get("versions").and_then(Value::as_array)
            && !versions.is_empty()
        {
            for version in versions {
                let Some(ver_name) = version
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let raw_schema = version
                    .get("schema")
                    .and_then(|schema| schema.get("openAPIV3Schema"))
                    .or(top_validation);
                let Some(raw_schema) = raw_schema else {
                    continue;
                };
                if raw_schema.is_null() {
                    continue;
                }
                out.push(LocalCrd {
                    group: group.to_owned(),
                    version: ver_name.to_owned(),
                    kind: kind.to_owned(),
                    uri: crd_schema_uri(path, group, ver_name, kind),
                    schema: convert_openapi_v3_schema(raw_schema.clone()),
                });
            }
        } else if let Some(raw_schema) = top_validation
            && !raw_schema.is_null()
            && let Some(ver_name) = spec
                .get("version")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
        {
            out.push(LocalCrd {
                group: group.to_owned(),
                version: ver_name.to_owned(),
                kind: kind.to_owned(),
                uri: crd_schema_uri(path, group, ver_name, kind),
                schema: convert_openapi_v3_schema(raw_schema.clone()),
            });
        }
    }
    Ok(out)
}

enum Exclusion {
    Exact(PathBuf),
    Glob { base: PathBuf, regex: Regex },
}

impl Exclusion {
    fn matches(&self, candidate: &Path) -> bool {
        match self {
            Self::Exact(path) => candidate == path,
            Self::Glob { base, regex } => candidate
                .strip_prefix(base)
                .is_ok_and(|rel| regex.is_match(&slash_path(rel)).unwrap_or(false)),
        }
    }
}

fn compile_exclusions(
    patterns: &[String],
    workspace: &Workspace,
    warnings: &mut Vec<String>,
) -> Vec<Exclusion> {
    let mut exclusions = Vec::new();
    for entry in patterns {
        let Some(raw) = entry.strip_prefix('!') else {
            continue;
        };
        let Some(resolved) = resolve_crd_entry(workspace, raw) else {
            continue;
        };
        let (base, glob_opt) = split_glob_base(&resolved);
        match glob_opt {
            None => exclusions.push(Exclusion::Exact(base)),
            Some(glob_tail) => match compile_anchored(&glob_tail) {
                Some(regex) => exclusions.push(Exclusion::Glob { base, regex }),
                None => warnings.push(format!("skipped invalid CRD glob '{entry}'")),
            },
        }
    }
    exclusions
}

fn collect_crd_files(
    patterns: &[String],
    workspace: &Workspace,
    exclusions: &[Exclusion],
    warnings: &mut Vec<String>,
) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    for entry in patterns {
        if entry.starts_with('!') || entry.trim().is_empty() {
            continue;
        }
        let Some(resolved) = resolve_crd_entry(workspace, entry) else {
            warnings.push(format!("skipped invalid CRD path '{entry}'"));
            continue;
        };
        let (base, glob_opt) = split_glob_base(&resolved);
        match glob_opt {
            None => {
                if !exclusions.iter().any(|ex| ex.matches(&base)) && seen.insert(base.clone()) {
                    files.push(base);
                }
            }
            Some(glob_tail) => {
                let Some(regex) = compile_anchored(&glob_tail) else {
                    warnings.push(format!("skipped invalid CRD glob '{entry}'"));
                    continue;
                };
                let max_depth = if glob_tail.split('/').any(|seg| seg.contains("**")) {
                    MAX_CRD_WALK_DEPTH
                } else {
                    glob_tail.split('/').filter(|seg| !seg.is_empty()).count()
                };
                let mut matched = Vec::new();
                walk_matching(&base, &base, &regex, max_depth, 0, &mut matched, warnings);
                matched.sort();
                for path in matched {
                    if !exclusions.iter().any(|ex| ex.matches(&path)) && seen.insert(path.clone()) {
                        files.push(path);
                    }
                }
            }
        }
    }
    files
}

fn walk_matching(
    base: &Path,
    dir: &Path,
    regex: &Regex,
    max_depth: usize,
    depth: usize,
    out: &mut Vec<PathBuf>,
    warnings: &mut Vec<String>,
) {
    if depth >= max_depth {
        return;
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            warnings.push(format!(
                "failed to read CRD directory '{}': {error}",
                dir.display()
            ));
            return;
        }
    };
    let mut children = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => children.push(entry),
            Err(error) => warnings.push(format!(
                "failed to read entry in '{}': {error}",
                dir.display()
            )),
        }
    }
    children.sort_by_key(std::fs::DirEntry::file_name);
    for entry in children {
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            walk_matching(base, &path, regex, max_depth, depth + 1, out, warnings);
        } else if let Ok(rel) = path.strip_prefix(base)
            && regex.is_match(&slash_path(rel)).unwrap_or(false)
        {
            out.push(path);
        }
    }
}

fn slash_path(path: &Path) -> String {
    let mut out = String::new();
    for component in path.components() {
        if let Component::Normal(part) = component {
            if !out.is_empty() {
                out.push('/');
            }
            out.push_str(&part.to_string_lossy());
        }
    }
    out
}

fn is_glob_segment(segment: &str) -> bool {
    segment.contains(['*', '?', '[', '{'])
}

fn split_glob_base(resolved: &str) -> (PathBuf, Option<String>) {
    let mut base = PathBuf::new();
    let mut glob_parts: Vec<String> = Vec::new();
    let mut in_glob = false;
    for component in Path::new(resolved).components() {
        match component {
            Component::Prefix(_) | Component::RootDir => {
                base.push(component.as_os_str());
            }
            Component::CurDir => {
                if !in_glob && base.as_os_str().is_empty() {
                    base.push(".");
                }
            }
            Component::ParentDir => {
                if in_glob {
                    glob_parts.push("..".to_owned());
                } else {
                    base.push("..");
                }
            }
            Component::Normal(part) => {
                let text = part.to_string_lossy();
                if !in_glob && is_glob_segment(&text) {
                    in_glob = true;
                }
                if in_glob {
                    glob_parts.push(text.into_owned());
                } else {
                    base.push(part);
                }
            }
        }
    }
    if !in_glob {
        return (base, None);
    }
    if base.as_os_str().is_empty() {
        base.push(".");
    }
    (base, Some(glob_parts.join("/")))
}

fn read_crd_file(path: &Path) -> Result<String, String> {
    let meta = path.metadata().map_err(|error| error.to_string())?;
    if !meta.is_file() {
        return Err("not a regular file".to_owned());
    }
    if meta.len() > MAX_BODY {
        return Err("file exceeds 64 MiB limit".to_owned());
    }
    let mut options = std::fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // A path can become a FIFO between metadata and open.
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path).map_err(|error| error.to_string())?;
    let meta = file.metadata().map_err(|error| error.to_string())?;
    if !meta.is_file() {
        return Err("not a regular file".to_owned());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BODY + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_BODY {
        return Err("file exceeds 64 MiB limit".to_owned());
    }
    String::from_utf8(bytes).map_err(|error| format!("invalid UTF-8: {error}"))
}

fn parse_gvk(document: &YamlDocument) -> Option<(String, String, String)> {
    let (api_version, kind) = group_version_kind(document)?;
    let mut parts = api_version.split('/');
    let first = parts.next()?;
    let (group, version) = parts
        .next()
        .map_or(("core", first), |version| (first, version));
    if group.is_empty() || version.is_empty() || kind.is_empty() {
        return None;
    }
    Some((group.to_owned(), version.to_owned(), kind))
}

/// `autoDetectBuiltinResource`: resolution preserves the original reference in `_$ref`.
fn builtin<'a>(schema: &'a Schema, type_name: &str) -> Option<&'a str> {
    let Val::Obj(root) = schema.root() else {
        return None;
    };
    let Some(Val::Arr(one_of)) = schema.node(*root).get("oneOf") else {
        return None;
    };
    schema.items(*one_of).iter().find_map(|branch| {
        let Val::Obj(branch) = branch else {
            return None;
        };
        let node = schema.node(*branch);
        let reference = node.get_str("_$ref").or_else(|| node.get_str("$ref"))?;
        (reference
            .replacen("_definitions.json#/definitions/", "", 1)
            .to_lowercase()
            == type_name)
            .then_some(reference)
    })
}

/// `getGroupVersionKindFromDocument` reads the top-level scalar properties.
fn group_version_kind(document: &YamlDocument) -> Option<(String, String)> {
    let ast = &document.ast;
    let AstKind::Object { properties } = &ast.node(ast.root()?).kind else {
        return None;
    };
    let (mut api_version, mut kind) = (None, None);
    for property in properties {
        let AstKind::Property {
            key: Some(key),
            value,
        } = ast.node(*property).kind
        else {
            continue;
        };
        let AstKind::String(key) = &ast.node(key).kind else {
            continue;
        };
        let target = match key.to_lossy().as_ref() {
            "apiVersion" => &mut api_version,
            "kind" => &mut kind,
            _ => continue,
        };
        *target = value.and_then(|id| match &ast.node(id).kind {
            AstKind::String(value) => Some(value.to_lossy().into_owned()),
            _ => None,
        });
    }
    Some((api_version?, kind?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use url::Url;

    #[test]
    fn additional_properties_matches_openapi2jsonschema() {
        let mut case1 = json!({"something": {"properties": {}}});
        additional_properties(&mut case1, false);
        assert_eq!(
            case1,
            json!({"something": {"properties": {}, "additionalProperties": false}})
        );

        let mut case2 = json!({"something": {"somethingelse": {}}});
        additional_properties(&mut case2, false);
        assert_eq!(case2, json!({"something": {"somethingelse": {}}}));

        let mut case3 = json!({
            "type": "object",
            "properties": {
                "properties": {
                    "type": "object",
                    "properties": {"name": {"type": "string"}}
                }
            }
        });
        additional_properties(&mut case3, false);
        assert_eq!(
            case3,
            json!({
                "type": "object",
                "properties": {
                    "properties": {
                        "type": "object",
                        "properties": {"name": {"type": "string"}},
                        "additionalProperties": false
                    }
                },
                "additionalProperties": false
            })
        );
    }

    #[test]
    fn convert_openapi_v3_schema_keeps_root_open_and_preserves_explicit_additional_properties() {
        let converted = convert_openapi_v3_schema(json!({
            "type": "object",
            "properties": {
                "spec": {
                    "type": "object",
                    "properties": {
                        "replicas": {"type": "integer"},
                        "labels": {
                            "type": "object",
                            "additionalProperties": true,
                            "properties": {"fixed": {"type": "string"}}
                        }
                    }
                }
            }
        }));
        assert_eq!(
            converted,
            json!({
                "type": "object",
                "properties": {
                    "spec": {
                        "type": "object",
                        "properties": {
                            "replicas": {"type": "integer"},
                            "labels": {
                                "type": "object",
                                "additionalProperties": true,
                                "properties": {"fixed": {"type": "string"}}
                            }
                        },
                        "additionalProperties": false
                    }
                }
            })
        );
    }

    #[test]
    fn replace_int_or_string_matches_openapi2jsonschema() {
        assert_eq!(
            replace_int_or_string(json!({"something": {"format": "int-or-string"}})),
            json!({"something": {"oneOf": [{"type": "string"}, {"type": "integer"}]}})
        );
        assert_eq!(
            replace_int_or_string(json!({"something": {"format": "string"}})),
            json!({"something": {"format": "string"}})
        );
        assert_eq!(
            replace_int_or_string(json!({
                "items": [{"port": {"format": "int-or-string"}}]
            })),
            json!({
                "items": [{"port": {"oneOf": [{"type": "string"}, {"type": "integer"}]}}]
            })
        );
    }

    #[test]
    fn extracts_v1_v1beta1_multidoc_and_list_crds() {
        let yaml = r"
apiVersion: apiextensions.k8s.io/v1
kind: CustomResourceDefinition
spec:
  group: cert-manager.io
  names:
    kind: Certificate
  versions:
    - name: v1
      schema:
        openAPIV3Schema:
          type: object
          properties:
            spec:
              type: object
              properties:
                secretName:
                  type: string
    - name: v1alpha2
      schema:
        openAPIV3Schema:
          type: object
---
apiVersion: apiextensions.k8s.io/v1beta1
kind: CustomResourceDefinition
spec:
  group: legacy.example.com
  version: v1beta1
  names:
    kind: Widget
  validation:
    openAPIV3Schema:
      type: object
      properties:
        spec:
          type: object
          properties:
            port:
              format: int-or-string
---
apiVersion: v1
kind: List
items:
  - apiVersion: apiextensions.k8s.io/v1beta1
    kind: CustomResourceDefinition
    spec:
      group: listed.example.com
      names:
        kind: Gadget
      versions:
        - name: v1alpha1
      validation:
        openAPIV3Schema:
          type: object
";
        let path = PathBuf::from(if cfg!(windows) {
            r"C:\work\crds.yaml"
        } else {
            "/work/crds.yaml"
        });
        let crds = extract_crds_from_yaml(&path, yaml).unwrap();
        assert_eq!(crds.len(), 4);
        assert_eq!(
            (
                crds[0].group.as_str(),
                crds[0].version.as_str(),
                crds[0].kind.as_str()
            ),
            ("cert-manager.io", "v1", "Certificate")
        );
        assert_eq!(
            crds[0].schema["properties"]["spec"]["additionalProperties"],
            json!(false)
        );
        assert_eq!(
            crds[2].schema["properties"]["spec"]["properties"]["port"],
            json!({"oneOf": [{"type": "string"}, {"type": "integer"}]})
        );
        assert_eq!(
            (
                crds[3].group.as_str(),
                crds[3].version.as_str(),
                crds[3].kind.as_str()
            ),
            ("listed.example.com", "v1alpha1", "Gadget")
        );

        let catalog = CrdCatalog::with_local(None, &crds);
        let parsed = oxyaml_syntax::parse(
            "apiVersion: CERT-MANAGER.IO/V1\nkind: certificate\n",
            &oxyaml_syntax::ParseOptions::default(),
        );
        let detected = catalog.detect_local(&parsed.documents[0]).unwrap();
        let expected_prefix = if cfg!(windows) {
            "file:///c:/work/crds.yaml?crd=cert-manager.io/v1/Certificate"
        } else {
            "file:///work/crds.yaml?crd=cert-manager.io/v1/Certificate"
        };
        assert_eq!(detected.as_str(), expected_prefix);
    }

    #[test]
    fn missing_and_invalid_crd_files_produce_warnings_and_do_not_abort() {
        let dir = std::env::temp_dir().join(format!("oxyaml-crd-warn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("crds")).unwrap();
        std::fs::write(dir.join("crds/bad.yaml"), "spec: [\n").unwrap();
        std::fs::write(
            dir.join("crds/good.yaml"),
            "apiVersion: apiextensions.k8s.io/v1\nkind: CustomResourceDefinition\nspec:\n  group: example.io\n  names:\n    kind: Item\n  versions:\n    - name: v1\n      schema:\n        openAPIV3Schema:\n          type: object\n",
        )
        .unwrap();

        let root_uri = Url::from_directory_path(&dir).unwrap();
        let workspace = Workspace::new(Some(root_uri.as_str()), Vec::new());
        let loaded = LocalCrds::load(
            &["missing.yaml".to_owned(), "crds/*.yaml".to_owned()],
            &workspace,
        );
        assert_eq!(loaded.schemas.len(), 1);
        assert_eq!(loaded.schemas[0].kind, "Item");
        assert_eq!(loaded.warnings.len(), 2, "{:?}", loaded.warnings);
        assert!(loaded.warnings[0].contains("missing.yaml"));
        assert!(loaded.warnings[1].contains("bad.yaml"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
