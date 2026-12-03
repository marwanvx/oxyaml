use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use anyhow::Result;
use oxyaml_ide::diagnostics::{Diagnostic, Severity};
use serde::Serialize;
use url::Url;

use crate::check::{FileDiagnostics, directory_uri, file_uri, write_pretty_json};

const SCHEMA_URI: &str = "https://json.schemastore.org/sarif-2.1.0.json";
const VERSION: &str = "2.1.0";
const COLUMN_KIND_UTF16: &str = "utf16CodeUnits";
const SRCROOT_ID: &str = "%SRCROOT%";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SarifLog<'a> {
    #[serde(rename = "$schema")]
    schema: &'static str,
    version: &'static str,
    runs: Vec<Run<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Run<'a> {
    tool: Tool<'a>,
    column_kind: &'static str,
    original_uri_base_ids: BTreeMap<&'static str, ArtifactLocation>,
    results: Vec<SarifResult<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Tool<'a> {
    driver: ToolComponent<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolComponent<'a> {
    name: &'static str,
    version: &'a str,
    information_uri: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SarifResult<'a> {
    rule_id: String,
    level: &'static str,
    message: Message<'a>,
    locations: Vec<Location>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Message<'a> {
    text: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Location {
    physical_location: PhysicalLocation,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PhysicalLocation {
    artifact_location: ArtifactLocation,
    region: Region,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ArtifactLocation {
    uri: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    uri_base_id: Option<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Region {
    start_line: u64,
    start_column: u64,
    end_line: u64,
    end_column: u64,
}

/// Writes diagnostics as a SARIF 2.1.0 log with `%SRCROOT%` anchored at `root`.
pub(crate) fn write_sarif(
    output: impl Write,
    root: &Path,
    files: &[FileDiagnostics],
) -> Result<()> {
    let root_url = directory_uri(root)?;
    let mut results = Vec::new();
    for file in files {
        if file.diagnostics.is_empty() {
            continue;
        }
        let location = artifact_location(&root_url, &file.path)?;
        for diagnostic in &file.diagnostics {
            results.push(to_result(diagnostic, location.clone()));
        }
    }
    let mut original_uri_base_ids = BTreeMap::new();
    original_uri_base_ids.insert(
        SRCROOT_ID,
        ArtifactLocation {
            uri: root_url.into(),
            uri_base_id: None,
        },
    );
    let log = SarifLog {
        schema: SCHEMA_URI,
        version: VERSION,
        runs: vec![Run {
            tool: Tool {
                driver: ToolComponent {
                    name: env!("CARGO_PKG_NAME"),
                    version: env!("CARGO_PKG_VERSION"),
                    information_uri: env!("CARGO_PKG_REPOSITORY"),
                },
            },
            column_kind: COLUMN_KIND_UTF16,
            original_uri_base_ids,
            results,
        }],
    };
    write_pretty_json(output, &log)
}

fn artifact_location(root_url: &Url, path: &Path) -> Result<ArtifactLocation> {
    let file_url = file_uri(path)?;
    if let Some(relative) = root_url.make_relative(&file_url)
        && !relative.is_empty()
        && relative != ".."
        && !relative.starts_with("../")
    {
        return Ok(ArtifactLocation {
            uri: relative,
            uri_base_id: Some(SRCROOT_ID),
        });
    }
    Ok(ArtifactLocation {
        uri: file_url.into(),
        uri_base_id: None,
    })
}

fn to_result(diagnostic: &Diagnostic, artifact_location: ArtifactLocation) -> SarifResult<'_> {
    let range = diagnostic.range;
    SarifResult {
        rule_id: rule_id(diagnostic),
        level: level(diagnostic.severity),
        message: Message {
            text: &diagnostic.message,
        },
        locations: vec![Location {
            physical_location: PhysicalLocation {
                artifact_location,
                region: Region {
                    start_line: u64::from(range.start.line) + 1,
                    start_column: u64::from(range.start.col) + 1,
                    end_line: u64::from(range.end.line) + 1,
                    end_column: u64::from(range.end.col) + 1,
                },
            },
        }],
    }
}

fn rule_id(diagnostic: &Diagnostic) -> String {
    if diagnostic.source.is_empty() {
        diagnostic.code.to_string()
    } else {
        format!("{}/{}", diagnostic.source, diagnostic.code)
    }
}

const fn level(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Information | Severity::Hint => "note",
    }
}
