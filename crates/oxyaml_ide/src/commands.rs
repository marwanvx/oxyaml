//! Shared LSP command definitions, `Command` builder, and `vscode-uri` helpers for code lens,
//! code actions, and `workspace/executeCommand`.
//!
//! Sources: `src/commands.ts`, `src/languageservice/services/yamlCommands.ts`, and `vscode-uri`.

use std::fmt::Write as _;

use serde_json::{Value, json};

/// `YamlCommands.JUMP_TO_SCHEMA` (`commands.ts`).
pub const JUMP_TO_SCHEMA: &str = "jumpToSchema";

/// Commands advertised in `executeCommandProvider.commands` (`yamlServerInit.ts`).
pub const COMMANDS: &[&str] = &[JUMP_TO_SCHEMA];

/// An LSP `Command` produced by code lenses and code actions.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Command {
    pub title: String,
    pub command: &'static str,
    pub arguments: Vec<String>,
}

/// Shared helper for `JumpToSchema` commands (`yamlCodeLens.ts` and `yamlCodeActions.ts`).
#[must_use]
pub fn jump_to_schema_command(title: impl Into<String>, schema_uri: impl Into<String>) -> Command {
    Command {
        title: title.into(),
        command: JUMP_TO_SCHEMA,
        arguments: vec![schema_uri.into()],
    }
}

/// Serializes an LSP [`Command`] to JSON.
#[must_use]
pub fn command_json(command: &Command) -> Value {
    json!({
        "title": command.title,
        "command": command.command,
        "arguments": command.arguments,
    })
}

/// Minimal `vscode-uri` representation (`URI.parse`, `URI.file`, `URI.from`, `with`, `fsPath`, `toString`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct VscodeUri {
    pub scheme: String,
    pub authority: String,
    pub path: String,
    pub query: String,
    pub fragment: String,
}

impl VscodeUri {
    fn new(
        scheme: impl Into<String>,
        authority: impl Into<String>,
        path: impl Into<String>,
        query: impl Into<String>,
        fragment: impl Into<String>,
    ) -> Self {
        let scheme = scheme.into();
        let scheme = if scheme.is_empty() {
            "file".to_owned()
        } else {
            scheme
        };
        let path = reference_resolution(&scheme, path.into());
        Self {
            scheme,
            authority: authority.into(),
            path,
            query: query.into(),
            fragment: fragment.into(),
        }
    }

    /// `URI.parse(value)` (`vscode-uri`).
    #[must_use]
    pub fn parse(value: &str) -> Self {
        let (scheme, rest) = match value.find(':') {
            Some(colon)
                if colon > 0
                    && !value[..colon]
                        .bytes()
                        .any(|b| matches!(b, b'/' | b'?' | b'#')) =>
            {
                (&value[..colon], &value[colon + 1..])
            }
            _ => ("", value),
        };
        let (authority, rest) = if let Some(after_slashes) = rest.strip_prefix("//") {
            let end = after_slashes
                .find(['/', '?', '#'])
                .unwrap_or(after_slashes.len());
            (&after_slashes[..end], &after_slashes[end..])
        } else {
            ("", rest)
        };
        let (path_and_query, fragment) = match rest.find('#') {
            Some(hash) => (
                &rest[..hash],
                rest[hash + 1..]
                    .split(['\r', '\n', '\u{2028}', '\u{2029}'])
                    .next()
                    .unwrap_or(""),
            ),
            None => (rest, ""),
        };
        let (path, query) = match path_and_query.find('?') {
            Some(q) => (&path_and_query[..q], &path_and_query[q + 1..]),
            None => (path_and_query, ""),
        };
        Self::new(
            scheme,
            percent_decode(authority),
            percent_decode(path),
            percent_decode(query),
            percent_decode(fragment),
        )
    }

    /// `URI.file(path)` (`vscode-uri`).
    #[must_use]
    pub fn file(path: &str) -> Self {
        let owned;
        let mut path = if cfg!(windows) {
            owned = path.replace('\\', "/");
            owned.as_str()
        } else {
            path
        };
        let mut authority = "";
        if let Some(after_slashes) = path.strip_prefix("//") {
            if let Some(slash) = after_slashes.find('/') {
                authority = &after_slashes[..slash];
                path = &after_slashes[slash..];
                if path.is_empty() {
                    path = "/";
                }
            } else {
                authority = after_slashes;
                path = "/";
            }
        }
        Self::new("file", authority, path, "", "")
    }

    /// `URI.from(...)` (`vscode-uri`).
    #[must_use]
    pub fn from_parts(
        scheme: impl Into<String>,
        authority: impl Into<String>,
        path: impl Into<String>,
        query: impl Into<String>,
        fragment: impl Into<String>,
    ) -> Self {
        Self::new(scheme, authority, path, query, fragment)
    }

    /// `uri.with({ path })` (`vscode-uri`).
    #[must_use]
    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.path = reference_resolution(&self.scheme, path.into());
        self
    }

    /// `uri.fsPath` (`uriToFsPath(this, false)` in `vscode-uri`).
    #[must_use]
    pub fn fs_path(&self) -> String {
        let bytes = self.path.as_bytes();
        let value = if !self.authority.is_empty() && self.path.len() > 1 && self.scheme == "file" {
            format!("//{}{}", self.authority, self.path)
        } else if bytes.len() >= 3
            && bytes[0] == b'/'
            && bytes[1].is_ascii_alphabetic()
            && bytes[2] == b':'
        {
            format!(
                "{}{}",
                char::from(bytes[1].to_ascii_lowercase()),
                &self.path[2..]
            )
        } else {
            self.path.clone()
        };
        if cfg!(windows) {
            value.replace('/', "\\")
        } else {
            value
        }
    }

    /// `uri.toString(false)` (`_asFormatted(this, false)` in `vscode-uri`).
    #[must_use]
    pub fn format_encoded(&self) -> String {
        let mut out = String::new();
        if !self.scheme.is_empty() {
            out.push_str(&self.scheme);
            out.push(':');
        }
        if !self.authority.is_empty() || self.scheme == "file" {
            out.push_str("//");
        }
        if !self.authority.is_empty() {
            let mut authority = self.authority.as_str();
            if let Some(at) = authority.find('@') {
                let userinfo = &authority[..at];
                authority = &authority[at + 1..];
                if let Some(colon) = userinfo.rfind(':') {
                    out.push_str(&encode_component(&userinfo[..colon], false, false));
                    out.push(':');
                    out.push_str(&encode_component(&userinfo[colon + 1..], false, true));
                } else {
                    out.push_str(&encode_component(userinfo, false, false));
                }
                out.push('@');
            }
            let lower = authority.to_lowercase();
            if let Some(colon) = lower.rfind(':') {
                out.push_str(&encode_component(&lower[..colon], false, true));
                out.push_str(&lower[colon..]);
            } else {
                out.push_str(&encode_component(&lower, false, true));
            }
        }
        if !self.path.is_empty() {
            let bytes = self.path.as_bytes();
            let path = if bytes.len() >= 3
                && bytes[0] == b'/'
                && bytes[2] == b':'
                && bytes[1].is_ascii_uppercase()
            {
                format!(
                    "/{}:{}",
                    char::from(bytes[1].to_ascii_lowercase()),
                    &self.path[3..]
                )
            } else if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_uppercase() {
                format!(
                    "{}:{}",
                    char::from(bytes[0].to_ascii_lowercase()),
                    &self.path[2..]
                )
            } else {
                self.path.clone()
            };
            out.push_str(&encode_component(&path, true, false));
        }
        if !self.query.is_empty() {
            out.push('?');
            out.push_str(&encode_component(&self.query, false, false));
        }
        if !self.fragment.is_empty() {
            out.push('#');
            out.push_str(&encode_component(&self.fragment, false, false));
        }
        out
    }
}

/// Rewrites the schema URI argument of `jumpToSchema` exactly as `yamlCommands.ts` does before
/// sending `window/showDocument`.
#[must_use]
pub fn jump_to_schema_target_uri(raw_uri: &str, workspace_folder_uris: &[&str]) -> String {
    let mut uri = raw_uri.to_owned();
    let is_windows_drive = |s: &str| {
        let b = s.as_bytes();
        b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'/' | b'\\')
    };

    if !uri.contains(':') && !uri.starts_with('/') {
        if workspace_folder_uris.len() == 1 {
            let ws_uri = VscodeUri::parse(workspace_folder_uris[0]);
            let combined = format!("{}{uri}", ws_uri.path);
            uri = ws_uri.with_path(combined).format_encoded();
        }
    } else if uri.starts_with("file://")
        && workspace_folder_uris.len() == 1
        && VscodeUri::parse(workspace_folder_uris[0]).scheme != "file"
    {
        let ws_uri = VscodeUri::parse(workspace_folder_uris[0]);
        let path_from_uri = VscodeUri::parse(&uri).path;
        uri = ws_uri.with_path(path_from_uri).format_encoded();
    } else if !uri.starts_with("file") && !uri.starts_with('/') && !is_windows_drive(&uri) {
        let orig_uri = VscodeUri::parse(&uri);
        #[allow(
            clippy::case_sensitive_file_extension_comparisons,
            reason = "yls uses case-sensitive endsWith('.json')"
        )]
        let path = if orig_uri.path.ends_with(".json") {
            orig_uri.path
        } else {
            format!("{}.json", orig_uri.path)
        };
        uri = VscodeUri::from_parts("json-schema", orig_uri.authority, path, "", uri)
            .format_encoded();
    }

    if uri.starts_with('/') || is_windows_drive(&uri) {
        uri = VscodeUri::file(&uri).format_encoded();
    }

    uri
}

/// Node `path.basename` on `uri.fsPath` (`schemaUtils.ts`).
#[must_use]
pub(crate) fn path_basename(path: &str) -> &str {
    let trimmed = if cfg!(windows) {
        path.trim_end_matches(['/', '\\'])
    } else {
        path.trim_end_matches('/')
    };
    if cfg!(windows) {
        trimmed.rsplit(['/', '\\']).next().unwrap_or("")
    } else {
        trimmed.rsplit('/').next().unwrap_or("")
    }
}

fn reference_resolution(scheme: &str, mut path: String) -> String {
    if matches!(scheme, "https" | "http" | "file") {
        if path.is_empty() {
            path.push('/');
        } else if !path.starts_with('/') {
            path.insert(0, '/');
        }
    }
    path
}

/// `percentDecode` in vscode-uri `src/uri.ts`.
fn percent_decode(input: &str) -> String {
    if !input.contains('%') {
        return input.to_owned();
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_alphanumeric()
            && bytes[i + 2].is_ascii_alphanumeric()
        {
            let start = i;
            while i + 2 < bytes.len()
                && bytes[i] == b'%'
                && bytes[i + 1].is_ascii_alphanumeric()
                && bytes[i + 2].is_ascii_alphanumeric()
            {
                i += 3;
            }
            decode_uri_component_graceful(&input[start..i], &mut out);
        } else {
            let ch = input[i..].chars().next().unwrap_or_default();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// `decodeURIComponentGraceful` in vscode-uri `src/uri.ts` leaves triplets up through the last
/// decoding error literal. Finding the valid suffix avoids recursive retries on untrusted input.
fn decode_uri_component_graceful(hex_run: &str, out: &mut String) {
    let bytes: Vec<_> = hex_run
        .as_bytes()
        .as_chunks::<3>()
        .0
        .iter()
        .map(|triplet| {
            std::str::from_utf8(&triplet[1..])
                .ok()
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                .unwrap_or(0xff)
        })
        .collect();
    let suffix = bytes
        .utf8_chunks()
        .last()
        .filter(|chunk| chunk.invalid().is_empty())
        .map_or("", |chunk| chunk.valid());
    out.push_str(&hex_run[..hex_run.len() - suffix.len() * 3]);
    out.push_str(suffix);
}

fn encode_component(input: &str, is_path: bool, is_authority: bool) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let unreserved = byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'.' | b'_' | b'~')
            || (is_path && byte == b'/')
            || (is_authority && matches!(byte, b'[' | b']' | b':'));
        if unreserved {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}
