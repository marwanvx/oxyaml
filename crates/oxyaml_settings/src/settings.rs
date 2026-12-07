//! The settings model and its yaml-language-server-compatible update rules.
//!
//! Ground truth: `out/src/languageserver/handlers/settingsHandlers.js` and `out/src/yamlSettings.js`
//! of the pinned oracle (tools/oracle). Values of the wrong type are ignored: a key that yls only
//! updates when present keeps its previous value, a key that yls resets on every update falls back
//! to its default (yls would store the raw value and treat it by JavaScript truthiness).

use serde::Serialize;
use serde_json::{Map, Value};

use crate::js;

const SCHEMASTORE_URL: &str = "https://www.schemastore.org/api/json/catalog.json";
const CRD_CATALOG_URL: &str = "https://raw.githubusercontent.com/datreeio/CRDs-catalog/main";
const DEFAULT_MAX_ITEMS_COMPUTED: u32 = 5000;
const DEFAULT_PRINT_WIDTH: u32 = 80;
const DEFAULT_INDENT: f64 = 2.0;
/// Upper bound for `[yaml] editor.tabSize`; yls would build any string `' '.repeat(n)` allows.
const MAX_INDENT: f64 = 256.0;

/// `yaml.style.flowMapping` and `flowSequence`: anything but `"forbid"` allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FlowStyle {
    Allow,
    Forbid,
}

/// `yaml.format.proseWrap`: anything but `"always"` and `"never"` preserves (as yls's formatter).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProseWrap {
    Always,
    Never,
    Preserve,
}

/// `yaml.yamlVersion`: `"1.1"` or `"1.2"` (anything else parses as 1.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum YamlVersion {
    #[serde(rename = "1.1")]
    V1_1,
    #[serde(rename = "1.2")]
    V1_2,
}

/// One `yaml.schemas` entry: a schema (URI or workspace path) and the globs it applies to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaAssociation {
    pub uri: String,
    pub file_match: Vec<String>,
}

/// `yaml.schemaStore` and `yaml.kubernetesCRDStore`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StoreSettings {
    pub enable: bool,
    pub url: String,
}

/// `yaml.format.*`. `trailing_comma` and `bracket_spacing` hold what yls's formatter effectively
/// uses (an unset value means prettier's default).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(
    clippy::struct_excessive_bools,
    reason = "mirrors the yaml.format.* settings 1:1"
)]
pub struct FormatSettings {
    pub enable: bool,
    pub single_quote: bool,
    pub preserve_quotes: bool,
    pub bracket_spacing: bool,
    pub prose_wrap: ProseWrap,
    pub print_width: u32,
    pub trailing_comma: bool,
}

/// `yaml.folding.*`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct FoldingSettings {
    pub regions: bool,
}

/// `yaml.suggest.*`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestSettings {
    pub parent_skeleton_selected_first: bool,
}

/// `yaml.style.*`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleSettings {
    pub flow_mapping: FlowStyle,
    pub flow_sequence: FlowStyle,
}

/// `http.proxy` and `http.proxyStrictSSL`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpSettings {
    pub proxy: String,
    #[serde(rename = "proxyStrictSSL")]
    pub proxy_strict_ssl: bool,
}

/// Every setting the server reads, with opt-in extensions disabled by default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(
    clippy::struct_excessive_bools,
    reason = "mirrors the yaml.* settings 1:1"
)]
pub struct Settings {
    pub validate: bool,
    pub hover: bool,
    pub hover_anchor: bool,
    pub completion: bool,
    pub hover_schema_source: bool,
    /// `yaml.schemas`, in the client's key order.
    pub schemas: Vec<SchemaAssociation>,
    /// Normalized to `vN.N.N`; `None` when unset or not a version.
    pub kubernetes_version: Option<String>,
    pub disable_schema_detection: Vec<String>,
    pub custom_tags: Vec<String>,
    pub max_items_computed: u32,
    pub folding: FoldingSettings,
    pub schema_store: StoreSettings,
    #[serde(rename = "kubernetesCRDStore")]
    pub kubernetes_crd_store: StoreSettings,
    #[serde(rename = "kubernetesCRDs")]
    pub kubernetes_crds: Vec<String>,
    pub yaml_version: YamlVersion,
    pub format: FormatSettings,
    pub disable_additional_properties: bool,
    pub disable_default_properties: bool,
    pub suggest: SuggestSettings,
    pub style: StyleSettings,
    pub key_ordering: bool,
    /// The indentation string derived from `[yaml] editor.tabSize`; `None` until one is set.
    pub indentation: Option<String>,
    /// A global `editor.tabSize` applies only to completion.
    #[serde(skip)]
    pub global_completion_indentation: Option<String>,
    /// Completion detects document indentation unless an editor setting disables detection.
    #[serde(skip)]
    pub detect_completion_indentation: bool,
    pub http: HttpSettings,
    /// `[yaml]` `yaml.validate` when the client sent a boolean there. yls asks for it per document
    /// (`resolveValidationState`) and it wins over `yaml.validate`.
    #[serde(skip)]
    pub scoped_validate: Option<bool>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            validate: true,
            hover: true,
            hover_anchor: true,
            completion: true,
            hover_schema_source: true,
            schemas: Vec::new(),
            kubernetes_version: None,
            disable_schema_detection: Vec::new(),
            custom_tags: Vec::new(),
            max_items_computed: DEFAULT_MAX_ITEMS_COMPUTED,
            folding: FoldingSettings::default(),
            schema_store: StoreSettings {
                enable: true,
                url: SCHEMASTORE_URL.to_owned(),
            },
            kubernetes_crd_store: StoreSettings {
                enable: true,
                url: CRD_CATALOG_URL.to_owned(),
            },
            kubernetes_crds: Vec::new(),
            yaml_version: YamlVersion::V1_2,
            format: FormatSettings {
                enable: true,
                single_quote: false,
                preserve_quotes: false,
                bracket_spacing: true,
                prose_wrap: ProseWrap::Preserve,
                print_width: DEFAULT_PRINT_WIDTH,
                trailing_comma: true,
            },
            disable_additional_properties: false,
            disable_default_properties: false,
            suggest: SuggestSettings {
                parent_skeleton_selected_first: false,
            },
            style: StyleSettings {
                flow_mapping: FlowStyle::Allow,
                flow_sequence: FlowStyle::Allow,
            },
            key_ordering: false,
            indentation: None,
            global_completion_indentation: None,
            detect_completion_indentation: true,
            http: HttpSettings {
                proxy: String::new(),
                proxy_strict_ssl: true,
            },
            scoped_validate: None,
        }
    }
}

/// The four configuration sections a client provides, as it sent them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sections {
    /// `yaml`
    pub yaml: Value,
    /// `http`
    pub http: Value,
    /// `[yaml]`: language-specific editor settings (`editor.tabSize`).
    pub yaml_editor: Value,
    /// `editor`
    pub editor: Value,
}

impl Sections {
    /// The section names, in the order of the `workspace/configuration` request.
    pub const NAMES: [&'static str; 4] = ["yaml", "http", "[yaml]", "editor"];

    /// From the result of a `workspace/configuration` request for [`NAMES`](Self::NAMES); missing
    /// or null entries stay null.
    #[must_use]
    pub fn from_pull(result: &Value) -> Self {
        let entry = |index: usize| result.get(index).cloned().unwrap_or(Value::Null);
        Self {
            yaml: entry(0),
            http: entry(1),
            yaml_editor: entry(2),
            editor: entry(3),
        }
    }

    /// From an object keyed by section name: `initializationOptions` or the `settings` of
    /// `workspace/didChangeConfiguration`.
    #[must_use]
    pub fn from_keyed(object: &Value) -> Self {
        let entry = |name: &str| object.get(name).cloned().unwrap_or(Value::Null);
        Self {
            yaml: entry("yaml"),
            http: entry("http"),
            yaml_editor: entry("[yaml]"),
            editor: entry("editor"),
        }
    }
}

impl Settings {
    /// Reads CLI settings with `yaml.*` keys at the top level or in a `[yaml]` table.
    /// When both forms supply a key, the value in `[yaml]` takes precedence.
    ///
    /// # Errors
    /// Returns the TOML parse error if the configuration is invalid.
    pub fn from_toml(source: &str) -> Result<Self, toml::de::Error> {
        let mut yaml: Map<String, Value> = toml::from_str(source)?;
        let http = yaml.shift_remove("http").unwrap_or_default();
        let yaml_editor = yaml.shift_remove("[yaml]").unwrap_or_default();
        let editor = yaml.shift_remove("editor").unwrap_or_default();
        if let Some(Value::Object(section)) = yaml.shift_remove("yaml") {
            yaml.extend(section);
        }
        let mut settings = Self::default();
        settings.apply(&Sections {
            yaml: Value::Object(yaml),
            http,
            yaml_editor,
            editor,
        });
        Ok(settings)
    }

    /// Folds a client's sections into the settings, as yls's `setConfiguration` does.
    ///
    /// Rules that are easy to get wrong (all taken from yls):
    /// * Only when present in `yaml`: `schemas`, `validate`, `hover`, `hoverAnchor`,
    ///   `completion`, `hoverSchemaSource`, `kubernetesVersion`, `format`, `suggest`,
    ///   `schemaStore`, `kubernetesCRDStore`. Everything else in `yaml` is reset to its default
    ///   when absent. A null `yaml` section changes nothing.
    /// * `format` present means unset members reset: `enable` and `singleQuote` to false (so
    ///   `"format": {}` disables the formatter), `bracketSpacing` and `trailingComma` to true.
    ///   `printWidth` 0 or invalid is 80.
    /// * `schemaStore` present without `enable` disables it. `kubernetesCRDStore.url` absent
    ///   resets to the default URL, an empty string keeps the current one.
    /// * `maxItemsComputed` is truncated; 0 or not a number is 5000.
    /// * `http` is reset on every update.
    /// * `indentation` is set only when `[yaml]` has a truthy `editor.tabSize`; it is
    ///   `tabSize` spaces when `editor.detectIndentation` is falsy and `editor` is present,
    ///   else 2 spaces.
    pub fn apply(&mut self, sections: &Sections) {
        if let Value::Object(yaml) = &sections.yaml {
            self.apply_yaml(yaml);
        }
        self.apply_http(&sections.http);
        self.scoped_validate = sections
            .yaml_editor
            .get("yaml.validate")
            .and_then(Value::as_bool);
        self.apply_indentation(&sections.yaml_editor, &sections.editor);
    }

    /// Whether diagnostics are published: the `[yaml]` scoped `yaml.validate` when set, else `yaml.validate`.
    #[must_use]
    pub fn validation_enabled(&self) -> bool {
        self.scoped_validate.unwrap_or(self.validate)
    }

    #[must_use]
    pub fn completion_indentation(&self) -> Option<&str> {
        self.global_completion_indentation
            .as_deref()
            .or(self.indentation.as_deref())
    }

    fn apply_yaml(&mut self, yaml: &Map<String, Value>) {
        if let Some(schemas) = yaml.get("schemas") {
            self.schemas = parse_schemas(schemas);
        }
        for (key, slot) in [
            ("validate", &mut self.validate),
            ("hover", &mut self.hover),
            ("hoverAnchor", &mut self.hover_anchor),
            ("completion", &mut self.completion),
            ("hoverSchemaSource", &mut self.hover_schema_source),
        ] {
            if let Some(Value::Bool(flag)) = yaml.get(key) {
                *slot = *flag;
            }
        }
        if let Some(version) = yaml.get("kubernetesVersion") {
            self.kubernetes_version = parse_kubernetes_version(version);
        }
        self.disable_schema_detection = match yaml.get("disableSchemaDetection") {
            Some(Value::Array(items)) => strings(items),
            Some(Value::String(text)) if !text.is_empty() => vec![text.clone()],
            _ => Vec::new(),
        };
        self.custom_tags = match yaml.get("customTags") {
            Some(Value::Array(items)) => strings(items),
            _ => Vec::new(),
        };
        self.max_items_computed = yaml
            .get("maxItemsComputed")
            .map_or(DEFAULT_MAX_ITEMS_COMPUTED, |value| {
                positive_u32(js::number(value)).unwrap_or(DEFAULT_MAX_ITEMS_COMPUTED)
            });
        self.folding.regions = yaml
            .get("folding")
            .and_then(|folding| folding.get("regions"))
            .and_then(Value::as_bool)
            .unwrap_or_default();
        if let Some(Value::Object(store)) = yaml.get("schemaStore") {
            self.schema_store.enable = flag_or(store, "enable", false);
            if let Some(Value::String(url)) = store.get("url").filter(|url| js::truthy(url)) {
                self.schema_store.url.clone_from(url);
            }
        }
        if let Some(Value::Object(store)) = yaml.get("kubernetesCRDStore") {
            self.kubernetes_crd_store.enable = flag_or(store, "enable", false);
            match store.get("url") {
                Some(Value::String(url)) if url.is_empty() => {}
                Some(Value::String(url)) => self.kubernetes_crd_store.url.clone_from(url),
                _ => CRD_CATALOG_URL.clone_into(&mut self.kubernetes_crd_store.url),
            }
        }
        self.kubernetes_crds = match yaml.get("kubernetesCRDs") {
            Some(Value::Array(items)) => strings(items),
            _ => Vec::new(),
        };
        self.yaml_version = match yaml.get("yamlVersion") {
            Some(Value::String(version)) if version == "1.1" => YamlVersion::V1_1,
            _ => YamlVersion::V1_2,
        };
        if let Some(Value::Object(format)) = yaml.get("format") {
            self.format = parse_format(format);
        }
        self.disable_additional_properties = flag_or(yaml, "disableAdditionalProperties", false);
        self.disable_default_properties = flag_or(yaml, "disableDefaultProperties", false);
        if let Some(Value::Object(suggest)) = yaml.get("suggest") {
            self.suggest.parent_skeleton_selected_first =
                flag_or(suggest, "parentSkeletonSelectedFirst", false);
        }
        let style = yaml.get("style");
        self.style = StyleSettings {
            flow_mapping: flow_style(style, "flowMapping"),
            flow_sequence: flow_style(style, "flowSequence"),
        };
        self.key_ordering = flag_or(yaml, "keyOrdering", false);
    }

    fn apply_http(&mut self, http: &Value) {
        self.http = HttpSettings {
            proxy: http
                .get("proxy")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            proxy_strict_ssl: http
                .get("proxyStrictSSL")
                .and_then(Value::as_bool)
                // yls defaults to false (no TLS verification); docs/DIFFERENCES.md #16
                .unwrap_or(true),
        };
    }

    fn apply_indentation(&mut self, yaml_editor: &Value, editor: &Value) {
        let scoped_tab_size = yaml_editor.get("editor.tabSize").filter(|v| js::truthy(v));
        let global_tab_size = editor.get("tabSize").filter(|v| js::truthy(v));
        self.detect_completion_indentation = scoped_tab_size.is_none()
            && editor.get("detectIndentation").and_then(Value::as_bool) != Some(false);
        let width = if let Some(size) = scoped_tab_size {
            let uses_tab_size = js::truthy(editor)
                && !js::truthy(editor.get("detectIndentation").unwrap_or(&Value::Null));
            if uses_tab_size {
                js::number(size)
            } else {
                DEFAULT_INDENT
            }
        } else if let Some(size) = global_tab_size {
            js::number(size)
        } else {
            return;
        };
        // NaN counts as 0 like `' '.repeat(NaN)`; yls throws on a negative count and keeps the old value.
        if width >= 0.0 || width.is_nan() {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "clamped to 0..=MAX_INDENT first"
            )]
            let count = width.clamp(0.0, MAX_INDENT) as usize;
            let indentation = " ".repeat(count);
            if scoped_tab_size.is_some() {
                self.indentation = Some(indentation);
                self.global_completion_indentation = None;
            } else {
                self.global_completion_indentation = Some(indentation);
            }
        }
    }
}

fn flag_or(object: &Map<String, Value>, key: &str, default: bool) -> bool {
    object.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn strings(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

/// `Math.trunc(Math.max(0, n)) || fallback`: a positive count, or `None` for 0 and NaN.
fn positive_u32(number: f64) -> Option<u32> {
    let truncated = number.max(0.0).trunc().min(f64::from(u32::MAX));
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=u32::MAX and truncated just above"
    )]
    let count = truncated as u32;
    (count > 0).then_some(count)
}

fn parse_schemas(value: &Value) -> Vec<SchemaAssociation> {
    let Value::Object(schemas) = value else {
        return Vec::new();
    };
    schemas
        .iter()
        .map(|(uri, globs)| SchemaAssociation {
            uri: uri.clone(),
            file_match: match globs {
                Value::Array(items) => strings(items),
                Value::String(glob) => vec![glob.clone()],
                _ => Vec::new(),
            },
        })
        .collect()
}

/// `/^v?(\d+)\.(\d+)\.(\d+)$/i` on the trimmed string, normalized to `vA.B.C`.
fn parse_kubernetes_version(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
    let parts: Vec<&str> = text.split('.').collect();
    let [major, minor, patch] = parts[..] else {
        return None;
    };
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    (digits(major) && digits(minor) && digits(patch)).then(|| format!("v{major}.{minor}.{patch}"))
}

fn parse_format(format: &Map<String, Value>) -> FormatSettings {
    let prose_wrap = match format.get("proseWrap").and_then(Value::as_str) {
        Some("always") => ProseWrap::Always,
        Some("never") => ProseWrap::Never,
        _ => ProseWrap::Preserve,
    };
    let print_width = format
        .get("printWidth")
        .and_then(|width| positive_u32(js::number(width)))
        .unwrap_or(DEFAULT_PRINT_WIDTH);
    FormatSettings {
        enable: flag_or(format, "enable", false),
        single_quote: flag_or(format, "singleQuote", false),
        preserve_quotes: flag_or(format, "preserveQuotes", false),
        bracket_spacing: flag_or(format, "bracketSpacing", true),
        prose_wrap,
        print_width,
        trailing_comma: flag_or(format, "trailingComma", true),
    }
}

fn flow_style(style: Option<&Value>, key: &str) -> FlowStyle {
    match style
        .and_then(|style| style.get(key))
        .and_then(Value::as_str)
    {
        Some("forbid") => FlowStyle::Forbid,
        _ => FlowStyle::Allow,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn applied(yaml: Value) -> Settings {
        let mut settings = Settings::default();
        settings.apply(&Sections {
            yaml,
            ..Sections::default()
        });
        settings
    }

    #[test]
    fn defaults_match_yls() {
        insta::assert_json_snapshot!(Settings::default());
    }

    #[test]
    fn a_realistic_pulled_configuration() {
        // What the VS Code YAML extension answers to the four-section pull.
        let pulled = json!([
            {
                "validate": true,
                "hover": true,
                "completion": true,
                "schemas": {
                    "https://json.schemastore.org/github-workflow.json": ".github/workflows/*.{yml,yaml}",
                    "kubernetes": ["k8s/**/*.yaml", "deploy/*.yml"],
                    "./local.schema.json": "local/*.yaml"
                },
                "customTags": ["!Ref", "!Sub scalar"],
                "schemaStore": {"enable": true, "url": "https://www.schemastore.org/api/json/catalog.json"},
                "kubernetesCRDStore": {"enable": false, "url": ""},
                "kubernetesCRDs": ["crds/*.yaml"],
                "format": {"enable": true, "singleQuote": true, "bracketSpacing": false,
                           "proseWrap": "always", "printWidth": 100},
                "style": {"flowMapping": "forbid", "flowSequence": "allow"},
                "maxItemsComputed": 10000,
                "yamlVersion": "1.1",
                "keyOrdering": true,
                "disableAdditionalProperties": true,
                "suggest": {"parentSkeletonSelectedFirst": true},
                "kubernetesVersion": "1.29.1",
                "disableSchemaDetection": "legacy/*.yaml"
            },
            {"proxy": "http://proxy.local:3128", "proxyStrictSSL": true},
            {"editor.tabSize": 4},
            {"detectIndentation": false}
        ]);
        let mut settings = Settings::default();
        settings.apply(&Sections::from_pull(&pulled));
        insta::assert_json_snapshot!(settings);
    }

    #[test]
    fn absent_keys_keep_their_previous_value_when_yls_only_updates_present_keys() {
        let mut settings = applied(json!({"validate": false, "schemas": {"a": "*.yaml"}}));
        settings.apply(&Sections {
            yaml: json!({"hover": false}),
            ..Sections::default()
        });
        assert!(!settings.validate);
        assert!(!settings.hover);
        assert_eq!(settings.schemas.len(), 1);
    }

    #[test]
    fn a_null_yaml_section_changes_nothing_in_yaml_but_resets_http() {
        let mut settings = applied(json!({"validate": false}));
        settings.http.proxy = "x".to_owned();
        settings.apply(&Sections::from_pull(&json!([null, null, null, null])));
        assert!(!settings.validate);
        assert_eq!(settings.http.proxy, "");
    }

    #[test]
    fn keys_yls_resets_fall_back_to_defaults() {
        let mut settings = applied(json!({"customTags": ["!a"], "keyOrdering": true}));
        settings.apply(&Sections {
            yaml: json!({}),
            ..Sections::default()
        });
        assert_eq!(settings.custom_tags.len(), 0);
        assert!(!settings.key_ordering);
    }

    #[test]
    fn an_empty_format_object_disables_the_formatter_like_yls() {
        let settings = applied(json!({"format": {}}));
        assert!(!settings.format.enable);
        assert!(settings.format.bracket_spacing);
        assert_eq!(settings.format.print_width, 80);
    }

    #[test]
    fn schema_store_without_enable_is_disabled_like_yls() {
        let settings =
            applied(json!({"schemaStore": {"url": "https://example.test/catalog.json"}}));
        assert!(!settings.schema_store.enable);
        assert_eq!(
            settings.schema_store.url,
            "https://example.test/catalog.json"
        );
    }

    #[test]
    fn crd_store_url_rules() {
        let custom = json!({"kubernetesCRDStore": {"enable": true, "url": "https://crds.test"}});
        let mut settings = applied(custom);
        assert_eq!(settings.kubernetes_crd_store.url, "https://crds.test");
        settings.apply(&Sections {
            yaml: json!({"kubernetesCRDStore": {"enable": true, "url": ""}}),
            ..Sections::default()
        });
        assert_eq!(settings.kubernetes_crd_store.url, "https://crds.test");
        settings.apply(&Sections {
            yaml: json!({"kubernetesCRDStore": {"enable": true}}),
            ..Sections::default()
        });
        assert_eq!(settings.kubernetes_crd_store.url, CRD_CATALOG_URL);
    }

    #[test]
    fn schemas_keep_the_client_key_order() {
        let settings = applied(json!({"schemas": {"z": "1", "a": ["2"], "m": "3"}}));
        let uris: Vec<&str> = settings.schemas.iter().map(|s| s.uri.as_str()).collect();
        assert_eq!(uris, ["z", "a", "m"]);
    }

    #[test]
    fn toml_keeps_schema_registration_order() {
        let settings = Settings::from_toml(
            r#"
            [yaml.schemas]
            "z.json" = "*.yml"
            "a.json" = ["*.yaml"]
            "m.json" = "deployment.yaml"
            "#,
        )
        .unwrap();
        let uris: Vec<_> = settings
            .schemas
            .iter()
            .map(|schema| schema.uri.as_str())
            .collect();
        assert_eq!(uris, ["z.json", "a.json", "m.json"]);
    }

    #[test]
    fn max_items_computed_is_truncated_and_zero_is_the_default() {
        assert_eq!(
            applied(json!({"maxItemsComputed": 12.9})).max_items_computed,
            12
        );
        assert_eq!(
            applied(json!({"maxItemsComputed": "7"})).max_items_computed,
            7
        );
        assert_eq!(
            applied(json!({"maxItemsComputed": 0})).max_items_computed,
            5000
        );
        assert_eq!(
            applied(json!({"maxItemsComputed": -3})).max_items_computed,
            5000
        );
        assert_eq!(
            applied(json!({"maxItemsComputed": "x"})).max_items_computed,
            5000
        );
    }

    #[test]
    fn kubernetes_version_is_normalized() {
        assert_eq!(
            applied(json!({"kubernetesVersion": " V1.29.0 "}))
                .kubernetes_version
                .as_deref(),
            Some("v1.29.0")
        );
        assert_eq!(
            applied(json!({"kubernetesVersion": "1.29"})).kubernetes_version,
            None
        );
        assert_eq!(
            applied(json!({"kubernetesVersion": "latest"})).kubernetes_version,
            None
        );
    }

    #[test]
    fn wrong_typed_flags_are_ignored() {
        let settings = applied(json!({"validate": "no", "hover": 0}));
        assert!(settings.validate);
        assert!(settings.hover);
    }

    fn indentation(yaml_editor: Value, editor: Value) -> Option<String> {
        let mut settings = Settings::default();
        settings.apply(&Sections {
            yaml_editor,
            editor,
            ..Sections::default()
        });
        settings.completion_indentation().map(str::to_owned)
    }

    #[test]
    fn indentation_uses_tab_size_unless_the_editor_detects_indentation() {
        let tab = json!({"editor.tabSize": 4});
        assert_eq!(
            indentation(tab.clone(), json!({"detectIndentation": false})).as_deref(),
            Some("    ")
        );
        assert_eq!(
            indentation(tab.clone(), json!({"detectIndentation": true})).as_deref(),
            Some("  ")
        );
        assert_eq!(indentation(tab, Value::Null).as_deref(), Some("  "));
        assert_eq!(
            indentation(json!({}), json!({"detectIndentation": false})),
            None
        );
    }

    #[test]
    fn indentation_falls_back_to_general_editor_tab_size() {
        assert_eq!(
            indentation(json!({}), json!({"tabSize": 4})).as_deref(),
            Some("    ")
        );
    }

    #[test]
    fn kubernetes_crds_parses_strings_and_resets_when_absent() {
        let mut settings = applied(json!({"kubernetesCRDs": ["crds/*.yaml", 42, "extra.yml"]}));
        assert_eq!(settings.kubernetes_crds, ["crds/*.yaml", "extra.yml"]);
        settings.apply(&Sections {
            yaml: json!({}),
            ..Sections::default()
        });
        assert_eq!(settings.kubernetes_crds.len(), 0);

        let toml_settings = Settings::from_toml(
            r#"
            kubernetesCRDs = ["crds.yaml"]
            [yaml]
            kubernetesCRDs = ["more/*.yaml"]
            "#,
        )
        .unwrap();
        assert_eq!(toml_settings.kubernetes_crds, ["more/*.yaml"]);
    }
}
