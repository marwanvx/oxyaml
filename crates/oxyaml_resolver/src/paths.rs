//! Schema locations as yls writes them: `utils/paths.js` and `checkSchemaURI` of `utils/schemaUrls.js`.

use std::borrow::{Borrow, Cow};
use std::fmt::Write as _;
use std::fs::{File, Metadata};
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::LazyLock;

use fancy_regex::Regex;
use oxyaml_schema::SchemaId;
use url::Url;

use crate::association::Source;

pub(crate) const EMPTY_SCHEMA_URL: &str = "vscode://schemas/empty";

pub(crate) fn open_regular_file(path: &Path, max_len: u64) -> Option<(File, Metadata)> {
    let supported = |m: &Metadata| m.is_file() && m.len() <= max_len;
    if !supported(&path.metadata().ok()?) {
        return None;
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // A path can become a FIFO between metadata and open.
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path).ok()?;
    let metadata = file.metadata().ok()?;
    supported(&metadata).then_some((file, metadata))
}

/// yls uses the original URI spelling for some diagnostics, metadata lookups and protocol results.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SchemaUri {
    id: SchemaId,
    spelling: Option<String>,
}

impl Borrow<str> for SchemaUri {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl Hash for SchemaUri {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl SchemaUri {
    #[must_use]
    pub fn new(uri: impl Into<String>) -> Self {
        let uri = uri.into();
        let id = SchemaId::new(&uri);
        let spelling = (uri != id.as_str()).then_some(uri);
        Self { id, spelling }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        self.spelling.as_deref().unwrap_or_else(|| self.id.as_str())
    }

    #[must_use]
    pub fn id(&self) -> &SchemaId {
        &self.id
    }

    #[must_use]
    pub fn is_detection_disabled(&self) -> bool {
        self.as_str() == EMPTY_SCHEMA_URL
    }
}

/// `DEFAULT_KUBERNETES_SCHEMA_VERSION`.
const DEFAULT_KUBERNETES_SCHEMA_VERSION: &str = "v1.34.1";

/// One workspace folder (`WorkspaceFolder`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Folder {
    pub name: String,
    pub uri: String,
}

/// `yamlSettings.workspaceFolders` and `workspaceRoot`.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Workspace {
    root: Option<WorkspaceRoot>,
    pub folders: Vec<Folder>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum WorkspaceRoot {
    Url(Url),
    Path(String),
}

impl Workspace {
    #[must_use]
    pub fn new(root: Option<&str>, folders: Vec<Folder>) -> Self {
        Self {
            root: root.map(|root| match Url::parse(root) {
                Ok(url) => WorkspaceRoot::Url(url),
                Err(_) => WorkspaceRoot::Path(root.to_owned()),
            }),
            folders,
        }
    }

    /// Resolves a workspace-relative path against a matching folder prefix or the workspace root.
    #[must_use]
    pub(crate) fn resolve_relative(&self, rel: &str) -> String {
        for folder in &self.folders {
            if let Some(rest) = rel.strip_prefix(&folder.name)
                && (rest.starts_with('/') || (cfg!(windows) && rest.starts_with('\\')))
            {
                return join(&uri_path(&folder.uri), rest);
            }
        }
        match &self.root {
            Some(WorkspaceRoot::Url(url)) => join(&fs_path(url), rel),
            Some(WorkspaceRoot::Path(path)) => join(path, rel),
            None => normalize(rel),
        }
    }
}

/// Converts a `file://` URL to a local filesystem path string, or resolves a path against `workspace`.
pub(crate) fn resolve_crd_entry(workspace: &Workspace, entry: &str) -> Option<String> {
    if entry.starts_with("file:") {
        return Url::parse(entry)
            .ok()
            .and_then(|url| url.to_file_path().ok())
            .map(|path| path.to_string_lossy().into_owned());
    }
    if is_absolute_schema_uri(entry) {
        return Some(normalize(entry));
    }
    Some(workspace.resolve_relative(entry))
}

/// Builds a `file://` URI for a local CRD schema with a `#group/version/kind` fragment.
pub(crate) fn crd_schema_uri(path: &Path, group: &str, version: &str, kind: &str) -> SchemaUri {
    let base =
        Url::from_file_path(path).map_or_else(|()| file_uri(&path.to_string_lossy()), String::from);
    let normalized_base = SchemaId::new(&base);
    // A `#` fragment would be read as a JSON pointer into the schema, so name the type in the query.
    SchemaUri::new(format!("{normalized_base}?crd={group}/{version}/{kind}"))
}

/// `isRelativePath` (`utils/paths.js`).
#[must_use]
fn is_relative_path(path: &str) -> bool {
    // shortcut: Rust's `\w` includes Unicode, use JS's ASCII class if non-ASCII paths diverge in parity.
    static RE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:(?:(?:\.\.?)|(?:[\w\-@. ]+))(?:/|\\\\?))*[\w\-. ]*\.[\w\-]+$").ok()
    });
    RE.as_ref()
        .is_some_and(|re| re.is_match(path).unwrap_or(false))
}

/// `relativeToAbsolutePath`: a path that starts with a workspace folder's name resolves inside that folder, any
/// other against the workspace root; without a root the path stays relative.
#[must_use]
fn relative_to_absolute_path(workspace: &Workspace, uri: &str) -> String {
    let resolved = workspace.resolve_relative(uri);
    if workspace.root.is_none()
        && !workspace.folders.iter().any(|folder| {
            uri.strip_prefix(&folder.name).is_some_and(|rest| {
                rest.starts_with('/') || (cfg!(windows) && rest.starts_with('\\'))
            })
        })
    {
        return resolved;
    }
    file_uri(&resolved)
}

/// `isKubernetes` of `utils/schemaUrls.js`: the keyword or a yannh/kubernetes-json-schema URL.
#[must_use]
pub fn is_kubernetes(uri: &str) -> bool {
    static RE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"^https://raw\.githubusercontent\.com/yannh/kubernetes-json-schema/master/v[0-9]+\.[0-9]+\.[0-9]+-standalone-strict/all\.json$").ok()
    });
    uri.trim().eq_ignore_ascii_case("kubernetes")
        || RE
            .as_ref()
            .is_some_and(|re| re.is_match(uri).unwrap_or(false))
}

/// `resolveSchemaRef` of `yamlSchemaService.js`: a modeline or `$schema` reference that is neither a `file:` nor an
/// http(s) URL is a path, relative to the directory of the YAML file, and becomes a `URI.file(...).toString(true)` URI.
#[must_use]
pub(crate) fn resolve_schema_ref(resource: &str, schema_ref: &str) -> String {
    if schema_ref.starts_with("file:") || schema_ref.starts_with("http") {
        return schema_ref.to_owned();
    }
    // `schemaRef.split('#', 2)` keeps the first two segments
    let (path, appendix) = match schema_ref.find('#') {
        Some(at) if at > 0 => {
            let mut segments = schema_ref.split('#');
            (
                segments.next().unwrap_or(schema_ref),
                segments.next().unwrap_or(""),
            )
        }
        _ => (schema_ref, ""),
    };
    let absolute = if is_absolute_path(path) {
        path.to_owned()
    } else {
        let file = uri_path(resource);
        let dir = file
            .rfind(|ch| ch == '/' || (cfg!(windows) && ch == '\\'))
            .map_or("", |at| &file[..at]);
        let mut joined = join(dir, path);
        if joined.len() > 1 && (joined.ends_with('/') || joined.ends_with('\\')) {
            joined.pop();
        }
        joined
    };
    // `toString(true)`: only `#` and `?` are escaped
    let mut uri = file_uri_unencoded(&absolute)
        .replace('#', "%23")
        .replace('?', "%3F");
    if !appendix.is_empty() {
        uri.push('#');
        uri.push_str(appendix);
    }
    uri
}

/// `checkSchemaURI`: the schema URL an entry of `yaml.schemas` stands for.
#[must_use]
fn check_schema_uri(workspace: &Workspace, uri: &str, kubernetes_version: Option<&str>) -> String {
    if uri.trim().eq_ignore_ascii_case("kubernetes") {
        return format!(
            "https://raw.githubusercontent.com/yannh/kubernetes-json-schema/master/{}-standalone-strict/all.json",
            kubernetes_version.unwrap_or(DEFAULT_KUBERNETES_SCHEMA_VERSION)
        );
    }
    if is_absolute_schema_uri(uri) {
        let path = uri.split('#').next().unwrap_or(uri);
        return format!("{}{}", file_uri(path), &uri[path.len()..]);
    }
    if is_relative_path(uri) {
        return relative_to_absolute_path(workspace, uri);
    }
    uri.to_owned()
}

/// `updateConfiguration` resolves settings paths before `configureSchemas` checks them again.
pub(crate) fn configured_schema_uri(
    workspace: &Workspace,
    uri: &str,
    kubernetes_version: Option<&str>,
    source: Source,
) -> SchemaUri {
    let resolved;
    let uri = if source == Source::Settings && is_relative_path(uri) {
        resolved = relative_to_absolute_path(workspace, uri);
        &resolved
    } else {
        uri
    };
    SchemaUri::new(check_schema_uri(workspace, uri, kubernetes_version))
}

/// `URI.file(path).toString()`: native Windows paths use yls's lowercase drive and encoded colon.
#[must_use]
fn file_uri(path: &str) -> String {
    file_uri_from_path(path, true)
}

/// `URI.file(path).toString(true)`: used for schema references after yls's path resolution.
fn file_uri_unencoded(path: &str) -> String {
    file_uri_from_path(path, false)
}

fn file_uri_from_path(path: &str, encode_path: bool) -> String {
    let windows_path;
    let path = if cfg!(windows) {
        windows_path = path.replace('\\', "/");
        windows_path.as_str()
    } else {
        path
    };
    if is_windows_drive_path(path) {
        let drive = path[..1].to_ascii_lowercase();
        let rest = if encode_path {
            encode(&path[1..], |b| b == b'/')
        } else {
            path[1..].to_owned()
        };
        format!("file:///{drive}{rest}")
    } else if let Some(rest) = path.strip_prefix("//") {
        let (authority, path) = if let Some(at) = rest.find('/') {
            (&rest[..at], &rest[at..])
        } else {
            (rest, "/")
        };
        if encode_path {
            format!(
                "file://{}{}",
                encode(authority, |_| false),
                encode(path, |b| b == b'/')
            )
        } else {
            format!("file://{authority}{path}")
        }
    } else if encode_path {
        format!("file://{}", encode(path, |b| b == b'/'))
    } else {
        format!("file://{path}")
    }
}

/// `encodeURIComponent(text)`.
#[must_use]
pub(crate) fn encode_uri_component(text: &str) -> String {
    encode(text, |b| b"!'()*".contains(&b))
}

fn encode(text: &str, extra: impl Fn(u8) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) || extra(byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// `URI.parse(uri).fsPath` of a `file:` URL.
fn fs_path(url: &Url) -> String {
    url.to_file_path().map_or_else(
        |()| url.path().to_owned(),
        |path| path.to_string_lossy().into_owned(),
    )
}

fn uri_path(uri: &str) -> Cow<'_, str> {
    match Url::parse(uri) {
        Ok(url) => Cow::Owned(fs_path(&url)),
        Err(_) => Cow::Borrowed(uri),
    }
}

/// `path.join(base, rest)`.
fn join(base: &str, rest: &str) -> String {
    if cfg!(windows) {
        let base = base.replace('/', "\\");
        let rest = rest.replace('/', "\\");
        let rest = rest.trim_start_matches('\\');
        normalize(&format!("{base}\\{rest}"))
    } else {
        normalize(&format!("{base}/{rest}"))
    }
}

/// `path.normalize` on the host platform.
fn normalize(path: &str) -> String {
    if cfg!(windows) {
        return normalize_windows(path);
    }
    normalize_posix(path)
}

fn normalize_posix(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    let mut out = parts.join("/");
    if absolute {
        out.insert(0, '/');
    } else if out.is_empty() {
        out.push('.');
    }
    if path.ends_with('/') && !out.ends_with('/') {
        out.push('/');
    }
    out
}

fn normalize_windows(path: &str) -> String {
    let path = path.replace('/', "\\");
    let unc = path.starts_with("\\\\");
    let has_drive = !unc && path.as_bytes().get(1) == Some(&b':');
    let drive = has_drive.then(|| &path[..2]);
    let after_prefix = if unc || has_drive {
        &path[2..]
    } else {
        path.as_str()
    };
    let rooted = unc || after_prefix.starts_with('\\');
    let after_root = if rooted && !unc {
        &after_prefix[1..]
    } else {
        after_prefix
    };
    let protected_parts = if unc { 2 } else { 0 };
    let mut parts: Vec<&str> = Vec::new();
    for part in after_root.split('\\') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.len() > protected_parts && parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !rooted {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }

    let mut out = String::new();
    if unc {
        out.push_str("\\\\");
    }
    if let Some(drive) = drive {
        out.push_str(drive);
    }
    if rooted && !unc {
        out.push('\\');
    }
    if !parts.is_empty() {
        if !out.is_empty() && !out.ends_with('\\') && (!has_drive || rooted) {
            out.push('\\');
        }
        out.push_str(&parts.join("\\"));
    }
    if path.ends_with('\\') && !out.ends_with('\\') {
        out.push('\\');
    }
    if out.is_empty() {
        out.push('.');
    }
    out
}

fn is_windows_drive_path(path: &str) -> bool {
    path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && path.as_bytes().get(1) == Some(&b':')
        && matches!(path.as_bytes().get(2), Some(b'/' | b'\\'))
}

fn is_absolute_path(path: &str) -> bool {
    path.starts_with('/')
        || (cfg!(windows) && (is_windows_drive_path(path) || path.starts_with('\\')))
}

fn is_absolute_schema_uri(path: &str) -> bool {
    path.starts_with('/')
        || is_windows_drive_path(path)
        || (cfg!(windows) && path.starts_with('\\'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace() -> Workspace {
        Workspace::new(
            Some("file:///work/root"),
            vec![Folder {
                name: "api".to_owned(),
                uri: "file:///work/api".to_owned(),
            }],
        )
    }

    #[test]
    fn relative_paths_are_recognized() {
        for yes in [
            "a.json",
            "./a.json",
            "../x/a.schema.json",
            "dir/a.yaml",
            r"dir\a.yaml",
        ] {
            assert!(is_relative_path(yes), "{yes}");
        }
        for no in [
            "https://x/a.json",
            "kubernetes",
            "/abs/a.json",
            "file:///a.json",
        ] {
            assert!(!is_relative_path(no), "{no}");
        }
    }

    #[test]
    fn schema_uris_resolve_against_folders_then_root() {
        let w = workspace();
        assert_eq!(
            check_schema_uri(&w, "api/s.json", None),
            "file:///work/api/s.json"
        );
        assert_eq!(
            check_schema_uri(&w, "./s.json", None),
            "file:///work/root/s.json"
        );
        assert_eq!(
            check_schema_uri(&w, "../s.json", None),
            "file:///work/s.json"
        );
        assert_eq!(
            check_schema_uri(&w, "/a b/s.json#/x", None),
            "file:///a%20b/s.json#/x"
        );
        assert_eq!(
            check_schema_uri(&w, "https://x/s.json", None),
            "https://x/s.json"
        );
        assert_eq!(
            check_schema_uri(&Workspace::default(), "s.json", None),
            "s.json"
        );
        assert!(
            check_schema_uri(&w, "Kubernetes", Some("v1.30.0"))
                .contains("/v1.30.0-standalone-strict/")
        );
    }

    #[test]
    fn windows_drive_schema_paths_use_vscode_uri_spelling() {
        let windows_uri = if cfg!(windows) {
            "file:///c%3A/work/schemas/main.json#/definitions/Thing"
        } else {
            "file:///c%3A%5Cwork%5Cschemas%5Cmain.json#/definitions/Thing"
        };
        assert_eq!(
            check_schema_uri(
                &Workspace::default(),
                r"C:\work\schemas\main.json#/definitions/Thing",
                None,
            ),
            windows_uri
        );
        assert_eq!(
            check_schema_uri(&Workspace::default(), "C:/work/schema.json", None),
            "file:///c%3A/work/schema.json"
        );
    }

    #[test]
    fn relative_schema_paths_resolve_against_a_windows_workspace_root() {
        let workspace = Workspace {
            root: Some(WorkspaceRoot::Path(r"C:\work\root".to_owned())),
            folders: Vec::new(),
        };
        let root_uri = if cfg!(windows) {
            "file:///c%3A/work/root/schema.json"
        } else {
            "file:///c%3A%5Cwork%5Croot/schema.json"
        };
        assert_eq!(
            check_schema_uri(&workspace, "schemas/../schema.json", None),
            root_uri
        );
    }

    #[test]
    fn windows_path_normalization_preserves_drive_and_share_roots() {
        assert_eq!(
            normalize_windows(r"C:\work\root\schemas\..\schema.json"),
            r"C:\work\root\schema.json"
        );
        assert_eq!(
            normalize_windows(r"\\server\share\schemas\..\schema.json"),
            r"\\server\share\schema.json"
        );
    }

    #[test]
    fn unc_file_paths_use_a_uri_authority() {
        assert_eq!(
            file_uri("//server/share/schema.json"),
            "file://server/share/schema.json"
        );
    }

    #[cfg(windows)]
    #[test]
    fn relative_schema_refs_resolve_from_a_windows_document_path() {
        let resource = Url::from_file_path(r"C:\work\manifest.yaml")
            .expect("absolute Windows path")
            .to_string();
        assert_eq!(
            resolve_schema_ref(&resource, "schema.json"),
            "file:///c:/work/schema.json"
        );
    }

    #[cfg(windows)]
    #[test]
    fn relative_schema_paths_resolve_inside_a_windows_workspace_folder() {
        let workspace = Workspace::new(
            Some("file:///C:/work"),
            vec![Folder {
                name: "api".to_owned(),
                uri: "file:///C:/work/api".to_owned(),
            }],
        );
        assert_eq!(
            check_schema_uri(&workspace, "api/schema.json", None),
            "file:///c%3A/work/api/schema.json"
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_unc_schema_paths_keep_the_share_authority() {
        assert_eq!(
            check_schema_uri(&Workspace::default(), r"\\server\share\schema.json", None),
            "file://server/share/schema.json"
        );
    }
}
