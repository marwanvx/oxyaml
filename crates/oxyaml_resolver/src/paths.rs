//! Schema locations as yls writes them: `utils/paths.js` and `checkSchemaURI` of `utils/schemaUrls.js`.

use std::fmt::Write as _;
use std::sync::LazyLock;

use fancy_regex::Regex;
use url::Url;

/// `EMPTY_SCHEMA_URL`: the schema of the files `yaml.disableSchemaDetection` matches, which accepts everything.
pub const EMPTY_SCHEMA_URL: &str = "vscode://schemas/empty";

/// `DEFAULT_KUBERNETES_SCHEMA_VERSION`.
pub const DEFAULT_KUBERNETES_SCHEMA_VERSION: &str = "v1.34.1";

/// One workspace folder (`WorkspaceFolder`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Folder {
    pub name: String,
    pub uri: String,
}

/// `yamlSettings.workspaceFolders` and `workspaceRoot`.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Workspace {
    pub root: Option<String>,
    pub folders: Vec<Folder>,
}

/// `isRelativePath`: `/^(((\.\.?)|([\w-@. ]+))(\/|\\\\?))*[\w-. ]*\.[\w-]+$/i`.
#[must_use]
pub fn is_relative_path(path: &str) -> bool {
    static RE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:(?:(?:\.\.?)|(?:[\w\-@. ]+))(?:/|\\\\?))*[\w\-. ]*\.[\w\-]+$").ok()
    });
    RE.as_ref()
        .is_some_and(|re| re.is_match(path).unwrap_or(false))
}

/// `relativeToAbsolutePath`: a path that starts with a workspace folder's name resolves inside that folder, any
/// other against the workspace root; without a root the path stays relative.
#[must_use]
pub fn relative_to_absolute_path(workspace: &Workspace, uri: &str) -> String {
    for folder in &workspace.folders {
        if let Some(rest) = uri.strip_prefix(&folder.name)
            && rest.starts_with('/')
        {
            return file_uri(&join(&fs_path(&folder.uri), rest));
        }
    }
    match &workspace.root {
        Some(root) => file_uri(&join(&fs_path(root), uri)),
        None => normalize(uri),
    }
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
/// http(s) URL is a path, relative to the directory of the YAML file, and becomes an unencoded `file:` URI.
/// shortcut: POSIX paths only, and a non-`file:` resource uses its URL path as the directory.
#[must_use]
pub fn resolve_schema_ref(resource: &str, schema_ref: &str) -> String {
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
    let absolute = if path.starts_with('/') {
        path.to_owned()
    } else {
        let file = fs_path(resource);
        let dir = file.rfind('/').map_or("", |at| &file[..at]);
        let joined = join(dir, path);
        joined
            .strip_suffix('/')
            .filter(|rest| !rest.is_empty())
            .map_or(joined.clone(), str::to_owned)
    };
    // `toString(true)`: only `#` and `?` are escaped
    let mut uri = format!(
        "file://{}",
        absolute.replace('#', "%23").replace('?', "%3F")
    );
    if !appendix.is_empty() {
        uri.push('#');
        uri.push_str(appendix);
    }
    uri
}

/// `checkSchemaURI`: the schema URL an entry of `yaml.schemas` stands for.
#[must_use]
pub fn check_schema_uri(
    workspace: &Workspace,
    uri: &str,
    kubernetes_version: Option<&str>,
) -> String {
    if uri.trim().eq_ignore_ascii_case("kubernetes") {
        return format!(
            "https://raw.githubusercontent.com/yannh/kubernetes-json-schema/master/{}-standalone-strict/all.json",
            kubernetes_version.unwrap_or(DEFAULT_KUBERNETES_SCHEMA_VERSION)
        );
    }
    if uri.starts_with('/') {
        let path = uri.split('#').next().unwrap_or(uri);
        return format!("{}{}", file_uri(path), &uri[path.len()..]);
    }
    if is_relative_path(uri) {
        return relative_to_absolute_path(workspace, uri);
    }
    uri.to_owned()
}

/// `URI.file(path).toString()` for a POSIX path: everything but unreserved characters and `/` is percent-encoded.
/// shortcut: Windows drive paths are not converted.
#[must_use]
pub fn file_uri(path: &str) -> String {
    format!("file://{}", encode(path, |b| b == b'/'))
}

/// `encodeURIComponent(text)`.
#[must_use]
pub fn encode_uri_component(text: &str) -> String {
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
fn fs_path(uri: &str) -> String {
    let Ok(url) = Url::parse(uri) else {
        return uri.to_owned();
    };
    url.to_file_path().map_or_else(
        |()| url.path().to_owned(),
        |path| path.to_string_lossy().into_owned(),
    )
}

/// `path.join(base, rest)`.
fn join(base: &str, rest: &str) -> String {
    normalize(&format!("{base}/{rest}"))
}

/// `path.posix.normalize`.
fn normalize(path: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace() -> Workspace {
        Workspace {
            root: Some("file:///work/root".to_owned()),
            folders: vec![Folder {
                name: "api".to_owned(),
                uri: "file:///work/api".to_owned(),
            }],
        }
    }

    #[test]
    fn relative_paths_are_recognized() {
        for yes in ["a.json", "./a.json", "../x/a.schema.json", "dir/a.yaml"] {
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
}
