use std::fmt::Write as _;

use gen_lsp_types::LspRequestMethod;
use lsp_server::ErrorCode;
use oxyaml_ide::code_actions::JUMP_TO_SCHEMA;
use oxyaml_ide::messages::request_failed;
use oxyaml_syntax::decode_uri_component;
use serde_json::{Value, json};

use crate::cancel::CancelToken;
use crate::ide_bridge::cancelled_error;
use crate::routes::HandlerResult;
use crate::scheduler::error;
use crate::session::Snapshot;

/// `executeCommand` in yls `languageserver/commandExecutor.ts`.
#[allow(
    clippy::needless_pass_by_value,
    reason = "the signature is fixed by the BackgroundRequest handler type"
)]
pub(crate) fn execute_command(
    snapshot: &Snapshot,
    token: &CancelToken,
    params: Value,
) -> HandlerResult {
    let failed = |message: &str| {
        error(
            ErrorCode::InternalError,
            &request_failed(LspRequestMethod::WorkspaceExecuteCommand.as_str(), message),
        )
    };
    let command = params["command"].as_str().unwrap_or("undefined");
    if command != JUMP_TO_SCHEMA {
        return Err(failed(&format!("Command '{command}' not found")));
    }
    let Some(arguments) = params["arguments"].as_array() else {
        return Err(failed(
            "Spread syntax requires ...iterable[Symbol.iterator] to be a function",
        ));
    };
    let Some(uri) = arguments
        .first()
        .and_then(Value::as_str)
        .filter(|uri| !uri.is_empty())
    else {
        return Ok(Value::Null);
    };
    jump_to_schema(snapshot, token, uri).map_err(|message| {
        if token.is_cancelled() {
            cancelled_error()
        } else {
            failed(&message)
        }
    })
}

/// The `jumpToSchema` callback in yls `services/yamlCommands.ts`.
fn jump_to_schema(snapshot: &Snapshot, token: &CancelToken, uri: &str) -> Result<Value, String> {
    let client = &snapshot.client_requests;
    let folders = client.request(
        LspRequestMethod::WorkspaceWorkspaceFolders.as_str(),
        Value::Null,
    )?;
    if token.is_cancelled() {
        return Err(String::new());
    }
    let uri = schema_document_uri(uri, &folders)?;
    let result = client.request(
        LspRequestMethod::WindowShowDocument.as_str(),
        json!({"uri": uri, "external": false, "takeFocus": true}),
    )?;
    // yls tests the result object itself, so {success: false} is still truthy.
    if matches!(result, Value::Null | Value::Bool(false)) {
        client.send_request(
            LspRequestMethod::WindowShowMessageRequest,
            json!({"type": 1, "message": format!("Cannot open {uri}"), "actions": []}),
        );
    }
    Ok(Value::Null)
}

/// URI branches of `registerCommands` in yls `services/yamlCommands.ts`.
#[allow(
    clippy::case_sensitive_file_extension_comparisons,
    reason = "yls checks endsWith('.json') case-sensitively"
)]
fn schema_document_uri(uri: &str, folders: &Value) -> Result<String, String> {
    let relative = !uri.contains(':') && !uri.starts_with('/');
    if folders.is_null() && (relative || uri.starts_with("file://")) {
        return Err("Cannot read properties of null (reading 'length')".to_owned());
    }
    let workspace = folders
        .as_array()
        .filter(|folders| folders.len() == 1)
        .and_then(|folders| folders[0]["uri"].as_str())
        .map(UriParts::parse);
    let mut uri = if relative {
        workspace.map_or_else(
            || uri.to_owned(),
            |mut workspace| {
                workspace.path.push_str(uri);
                workspace.to_string()
            },
        )
    } else if let Some(mut workspace) =
        workspace.filter(|workspace| uri.starts_with("file://") && workspace.scheme != "file")
    {
        workspace.path = UriParts::parse(uri).path;
        workspace.to_string()
    } else if !uri.starts_with("file") && !uri.starts_with('/') && !is_windows_path(uri) {
        let original = UriParts::parse(uri);
        let mut path = original.path;
        if !path.ends_with(".json") {
            path.push_str(".json");
        }
        UriParts {
            scheme: "json-schema",
            authority: original.authority,
            path,
            query: String::new(),
            fragment: uri.to_owned(),
        }
        .to_string()
    } else {
        uri.to_owned()
    };
    if uri.starts_with('/') || is_windows_path(&uri) {
        uri = UriParts::file(&uri).to_string();
    }
    Ok(uri)
}

/// The Windows drive test in yls `services/yamlCommands.ts`.
fn is_windows_path(path: &str) -> bool {
    matches!(
        path.as_bytes(),
        [b'a'..=b'z' | b'A'..=b'Z', b':', b'/' | b'\\', ..]
    )
}

struct UriParts<'a> {
    scheme: &'a str,
    authority: String,
    path: String,
    query: String,
    fragment: String,
}

impl<'a> UriParts<'a> {
    /// `URI.parse` in vscode-uri `src/uri.ts`, for the command's schema and workspace URIs.
    fn parse(uri: &'a str) -> Self {
        let (scheme, rest) = uri
            .split_once(':')
            .filter(|(scheme, _)| !scheme.is_empty() && !scheme.contains(['/', '?', '#']))
            .unwrap_or(("file", uri));
        let (authority, rest) = rest.strip_prefix("//").map_or(("", rest), |uri| {
            uri.split_at(uri.find(['/', '?', '#']).unwrap_or(uri.len()))
        });
        let (rest, fragment) = rest.split_once('#').unwrap_or((rest, ""));
        let fragment = fragment
            .split(['\r', '\n', '\u{2028}', '\u{2029}'])
            .next()
            .unwrap_or("");
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let mut path = percent_decode(path);
        if matches!(scheme, "http" | "https" | "file") && !path.starts_with('/') {
            path.insert(0, '/');
        }
        Self {
            scheme,
            authority: percent_decode(authority),
            path,
            query: percent_decode(query),
            fragment: percent_decode(fragment),
        }
    }

    /// `URI.file` in vscode-uri `src/uri.ts`.
    fn file(path: &str) -> Self {
        let windows;
        let path = if cfg!(windows) {
            windows = path.replace('\\', "/");
            windows.as_str()
        } else {
            path
        };
        let (authority, path) = path.strip_prefix("//").map_or(("", path), |path| {
            path.split_at(path.find('/').unwrap_or(path.len()))
        });
        let path = if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        };
        Self {
            scheme: "file",
            authority: authority.to_owned(),
            path,
            query: String::new(),
            fragment: String::new(),
        }
    }
}

impl std::fmt::Display for UriParts<'_> {
    /// `_asFormatted` in vscode-uri `src/uri.ts` with encoding enabled.
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{}:", self.scheme)?;
        if self.scheme == "file" || !self.authority.is_empty() {
            out.write_str("//")?;
        }
        let authority = if let Some((userinfo, authority)) = self.authority.split_once('@') {
            if let Some((user, password)) = userinfo.rsplit_once(':') {
                encode(out, user, b"")?;
                out.write_char(':')?;
                encode(out, password, b"[]:")?;
            } else {
                encode(out, userinfo, b"")?;
            }
            out.write_char('@')?;
            authority
        } else {
            &self.authority
        };
        let authority = authority.to_lowercase();
        let (host, port) = authority.split_at(authority.rfind(':').unwrap_or(authority.len()));
        encode(out, host, b"[]:")?;
        out.write_str(port)?;
        let mut path = self.path.clone();
        let drive = usize::from(path.starts_with('/'));
        if path.as_bytes().get(drive + 1) == Some(&b':')
            && let Some(letter) = path.get_mut(drive..drive + 1)
        {
            letter.make_ascii_lowercase();
        }
        encode(out, &path, b"/")?;
        for (marker, component) in [('?', &self.query), ('#', &self.fragment)] {
            if !component.is_empty() {
                out.write_char(marker)?;
                encode(out, component, b"")?;
            }
        }
        Ok(())
    }
}

/// `encodeURIComponentFast` in vscode-uri `src/uri.ts`.
fn encode(out: &mut std::fmt::Formatter<'_>, component: &str, allowed: &[u8]) -> std::fmt::Result {
    for byte in component.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) || allowed.contains(&byte) {
            out.write_char(char::from(byte))?;
        } else {
            write!(out, "%{byte:02X}")?;
        }
    }
    Ok(())
}

/// `percentDecode` in vscode-uri `src/uri.ts`, including recovery after malformed escapes.
fn percent_decode(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let count = rest
            .as_bytes()
            .as_chunks::<3>()
            .0
            .iter()
            .take_while(|chunk| {
                chunk[0] == b'%' && chunk[1..].iter().all(u8::is_ascii_alphanumeric)
            })
            .count();
        let (mut run, tail) = rest.split_at((count * 3).max(1));
        while !run.is_empty() {
            if let Ok(decoded) = decode_uri_component(run) {
                out.push_str(&decoded);
                break;
            }
            let (literal, suffix) = run.split_at(run.len().min(3));
            out.push_str(literal);
            run = suffix;
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}
