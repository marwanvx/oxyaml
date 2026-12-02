//! The parts of `vscode-uri` the validator uses: `URI.parse(value)` (non-strict) for `format: uri`, and
//! `URI.parse(url).toString()` for the label of a problem's source.

use oxyaml_syntax::decode_uri_component;

struct Uri {
    scheme: String,
    authority: String,
    path: String,
    query: String,
    fragment: String,
}

/// `^(([^:/?#]+?):)?(\/\/([^/?#]*))?([^?#]*)(\?([^#]*))?(#(.*))?`
fn split(value: &str) -> [&str; 5] {
    let (scheme, rest) = match value.find([':', '/', '?', '#']) {
        Some(i) if i > 0 && value.as_bytes()[i] == b':' => (&value[..i], &value[i + 1..]),
        _ => ("", value),
    };
    let (authority, rest) = match rest.strip_prefix("//") {
        Some(r) => {
            let end = r.find(['/', '?', '#']).unwrap_or(r.len());
            (&r[..end], &r[end..])
        }
        None => ("", rest),
    };
    let path_end = rest.find(['?', '#']).unwrap_or(rest.len());
    let (path, rest) = rest.split_at(path_end);
    let (query, fragment) = match rest.strip_prefix('?') {
        Some(q) => match q.find('#') {
            Some(i) => (&q[..i], &q[i + 1..]),
            None => (q, ""),
        },
        None => ("", rest.strip_prefix('#').unwrap_or("")),
    };
    [scheme, authority, path, query, fragment]
}

/// `percentDecode`: runs of `%XX` decode as UTF-8, a malformed run keeps its first three characters and retries.
fn percent_decode(s: &str) -> String {
    if !s.contains('%') {
        return s.to_owned();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        let run = &rest[at..];
        let mut end = 0;
        while run[end..].starts_with('%')
            && run.len() >= end + 3
            && run.is_char_boundary(end + 3)
            && run[end + 1..end + 3]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric())
        {
            end += 3;
        }
        if end == 0 {
            out.push('%');
            rest = &run[1..];
            continue;
        }
        out.push_str(&decode_graceful(&run[..end]));
        rest = &run[end..];
    }
    out.push_str(rest);
    out
}

fn decode_graceful(s: &str) -> String {
    match decode_uri_component(s) {
        Ok(d) => d,
        Err(()) if s.len() > 3 => format!("{}{}", &s[..3], decode_graceful(&s[3..])),
        Err(()) => s.to_owned(),
    }
}

fn parse(value: &str) -> Uri {
    let [scheme, authority, path, query, fragment] = split(value);
    let scheme = if scheme.is_empty() { "file" } else { scheme };
    let path = percent_decode(path);
    let path = match scheme {
        "https" | "http" | "file" if path.is_empty() => "/".to_owned(),
        "https" | "http" | "file" if !path.starts_with('/') => format!("/{path}"),
        _ => path,
    };
    Uri {
        scheme: scheme.to_owned(),
        authority: percent_decode(authority),
        path,
        query: percent_decode(query),
        fragment: percent_decode(fragment),
    }
}

/// `/^\w[\w\d+.-]*$/`
fn scheme_ok(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '.' | '-'))
}

/// The error message of `URI.parse(value)` (the checks of `_validateUri` that non-strict parsing can fail).
pub(crate) fn parse_error(value: &str) -> Option<&'static str> {
    let [scheme, ..] = split(value);
    (!scheme.is_empty() && !scheme_ok(scheme))
        .then_some("[UriError]: Scheme contains illegal characters.")
}

/// `encodeURIComponentFast(s, isPath, isAuthority)`.
fn encode(s: &str, is_path: bool, is_authority: bool, out: &mut String) {
    for c in s.chars() {
        let keep = c.is_ascii_alphanumeric()
            || matches!(c, '-' | '.' | '_' | '~')
            || (is_path && c == '/')
            || (is_authority && matches!(c, '[' | ']' | ':'));
        if keep {
            out.push(c);
        } else {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
}

/// `URI.parse(value).toString()`.
pub(crate) fn normalize(value: &str) -> String {
    let u = parse(value);
    let mut res = String::new();
    if !u.scheme.is_empty() {
        res.push_str(&u.scheme);
        res.push(':');
    }
    if !u.authority.is_empty() || u.scheme == "file" {
        res.push_str("//");
    }
    if !u.authority.is_empty() {
        let mut authority = u.authority.as_str();
        if let Some(at) = authority.find('@') {
            let userinfo = &authority[..at];
            authority = &authority[at + 1..];
            match userinfo.rfind(':') {
                None => encode(userinfo, false, false, &mut res),
                Some(c) => {
                    encode(&userinfo[..c], false, false, &mut res);
                    res.push(':');
                    encode(&userinfo[c + 1..], false, true, &mut res);
                }
            }
            res.push('@');
        }
        let authority = authority.to_lowercase();
        match authority.rfind(':') {
            None => encode(&authority, false, true, &mut res),
            Some(c) => {
                encode(&authority[..c], false, true, &mut res);
                res.push_str(&authority[c..]);
            }
        }
    }
    if !u.path.is_empty() {
        let mut path = u.path.clone();
        let b = path.as_bytes();
        // a Windows drive letter is lower-cased
        if b.len() >= 3 && b[0] == b'/' && b[2] == b':' && b[1].is_ascii_uppercase() {
            path = format!("/{}{}", char::from(b[1].to_ascii_lowercase()), &path[2..]);
        } else if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_uppercase() {
            path = format!("{}{}", char::from(b[0].to_ascii_lowercase()), &path[1..]);
        }
        encode(&path, true, false, &mut res);
    }
    if !u.query.is_empty() {
        res.push('?');
        encode(&u.query, false, false, &mut res);
    }
    if !u.fragment.is_empty() {
        res.push('#');
        encode(&u.fragment, false, false, &mut res);
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_like_vscode_uri() {
        assert_eq!(
            normalize("file:///default_schema_id.yaml"),
            "file:///default_schema_id.yaml"
        );
        assert_eq!(
            normalize("http://Example.com/a b"),
            "http://example.com/a%20b"
        );
        assert_eq!(normalize("foo"), "file:///foo");
    }

    #[test]
    fn only_a_bad_scheme_is_a_parse_error() {
        assert!(parse_error("my app:x").is_some());
        assert!(parse_error("a/b:c").is_none());
        assert!(parse_error("https://x").is_none());
    }
}
