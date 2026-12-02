//! Schema identity and URL helpers (yls `normalizeId`, `toDisplayString`, the workspace context's `resolveRelativePath`).

use std::fmt;

use url::Url;

/// The identity of a schema document: its URL, normalized as yls's `normalizeId` does. The only place that normalizes.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct SchemaId(String);

impl SchemaId {
    #[must_use]
    pub fn new(url: &str) -> Self {
        SchemaId(normalize_id(url))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SchemaId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

const JSON_SCHEMA_HTTP: &str = "http://json-schema.org/";
const JSON_SCHEMA_HTTPS: &str = "https://json-schema.org/";

/// yls `normalizeId`: `http://json-schema.org/` becomes `https://`; then `URI.parse(id).toString(true)`, which drops
/// an empty fragment (`#`), lower-cases the authority and a drive letter and leaves the rest alone.
pub(crate) fn normalize_id(id: &str) -> String {
    let id = match id.strip_prefix(JSON_SCHEMA_HTTP) {
        Some(rest) => format!("{JSON_SCHEMA_HTTPS}{rest}"),
        None => id.to_owned(),
    };
    let id = id.strip_suffix('#').unwrap_or(&id);
    let Some((scheme, rest)) = id.split_once("://") else {
        return id.to_owned();
    };
    if scheme.is_empty()
        || !scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
    {
        return id.to_owned();
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    let authority = match authority.rsplit_once('@') {
        Some((user, host)) => format!("{user}@{}", host.to_lowercase()),
        None => authority.to_lowercase(),
    };
    let mut tail = tail.to_owned();
    let b = tail.as_bytes();
    if b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_uppercase() && b[2] == b':' {
        tail[1..2].make_ascii_lowercase();
    }
    format!("{scheme}://{authority}{tail}")
}

/// yls `toDisplayString`: the file system path of a `file:` URL, any other URL unchanged.
pub(crate) fn display_string(url: &str) -> String {
    if let Ok(u) = Url::parse(url)
        && u.scheme() == "file"
    {
        return u.to_file_path().map_or_else(
            |()| {
                oxyaml_syntax::decode_uri_component(u.path())
                    .unwrap_or_else(|()| u.path().to_owned())
            },
            |path| path.to_string_lossy().into_owned(),
        );
    }
    url.to_owned()
}

/// `new URL(reference, base).toString()`; `Err` carries V8's message for a URL that does not parse.
pub(crate) fn resolve_relative(base: &str, reference: &str) -> Result<String, String> {
    let base = Url::parse(base).map_err(|_| "Invalid URL".to_owned())?;
    base.join(reference)
        .map(String::from)
        .map_err(|_| "Invalid URL".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_like_yls() {
        assert_eq!(
            normalize_id("http://json-schema.org/draft-07/schema#"),
            "https://json-schema.org/draft-07/schema"
        );
        assert_eq!(
            normalize_id("HTTPS://Example.COM/A#"),
            "HTTPS://example.com/A"
        );
        assert_eq!(normalize_id("file:///C:/x.json"), "file:///c:/x.json");
        assert_eq!(normalize_id("kubernetes"), "kubernetes");
    }

    #[test]
    fn resolves_like_whatwg() {
        assert_eq!(
            resolve_relative("https://a/b/c.json", "d.json#/x").unwrap(),
            "https://a/b/d.json#/x"
        );
        assert_eq!(
            resolve_relative("https://a/b/c.json", "#").unwrap(),
            "https://a/b/c.json#"
        );
        assert!(resolve_relative("nonsense", "x").is_err());
    }
}
