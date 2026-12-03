//! Kubernetes schema selection by `GroupVersionKind`.

use oxyaml_schema::{Schema, SchemaId, Val};
use oxyaml_syntax::{AstKind, YamlDocument};

use crate::paths::SchemaUri;

/// The configured prefix for CRD schema URLs. yls appends paths literally to the setting.
pub struct CrdCatalog(String);

impl CrdCatalog {
    #[must_use]
    pub fn new(base: String) -> Self {
        Self(base)
    }

    /// `autoDetectKubernetesSchema` (`k8sSchemaUtil.js`).
    pub(crate) fn detect(
        &self,
        document: &YamlDocument,
        schema: &Schema,
        schema_id: &SchemaId,
    ) -> Option<SchemaUri> {
        let (api_version, kind) = group_version_kind(document)?;
        let mut parts = api_version.split('/');
        let first = parts.next()?;
        let (group, version) = parts
            .next()
            .map_or(("core", first), |version| (first, version));
        if group.is_empty() || version.is_empty() || kind.is_empty() {
            return None;
        }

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
        if matches!(group, "core" | "apiextensions.k8s.io") {
            return None;
        }
        if [group, &kind]
            .iter()
            .any(|part| part.contains("..") || part.contains(['?', '#']))
        {
            return None;
        }
        let (group, version, kind) = (
            group.to_lowercase(),
            version.to_lowercase(),
            kind.to_lowercase(),
        );
        let base = &self.0;
        Some(SchemaUri::new(if gvk.contains("openshift.io") {
            // shortcut: OpenShift catalog version is pinned to 4.15, follow the next yls pin on an oracle upgrade.
            format!("{base}/openshift/v4.15-strict/{kind}_{group}_{version}.json")
        } else {
            format!("{base}/{group}/{kind}_{version}.json")
        }))
    }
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
