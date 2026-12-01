//! Port of eemeli/yaml 2.8.3 `src/doc/directives.js` (`Directives`): `%YAML`/`%TAG` handling and tag resolution.

use crate::errors;
use crate::js::{decode_uri_component, trim};

/// `yaml.version`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Version {
    V1_1,
    V1_2,
}

impl Version {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Version::V1_1 => "1.1",
            Version::V1_2 => "1.2",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct YamlDirective {
    /// `true` once a `%YAML` directive was seen.
    pub explicit: bool,
    pub version: Version,
}

const DEFAULT_YAML: YamlDirective = YamlDirective {
    explicit: false,
    version: Version::V1_2,
};

fn default_tags() -> Vec<(String, String)> {
    vec![("!!".to_owned(), "tag:yaml.org,2002:".to_owned())]
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Directives {
    pub yaml: YamlDirective,
    /// Tag handles in insertion order: (`!!`, `tag:yaml.org,2002:`) first.
    pub tags: Vec<(String, String)>,
    /// `directives.docStart`: the `---` marker was present.
    pub doc_start: bool,
    /// `directives.docEnd`: the `...` marker was present.
    pub doc_end: bool,
    /// Only set on the stream-level instance, for YAML 1.1 (`atNextDocument`).
    at_next_document: bool,
}

impl Directives {
    /// `new Directives({ version })`.
    #[must_use]
    pub fn new(version: Version) -> Self {
        Directives {
            yaml: YamlDirective {
                version,
                ..DEFAULT_YAML
            },
            tags: default_tags(),
            doc_start: false,
            doc_end: false,
            at_next_document: false,
        }
    }

    /// `atDocument()`: the directives of the document starting now; updates the stream state for the next one.
    #[must_use]
    pub fn at_document(&mut self) -> Directives {
        let res = Directives {
            yaml: self.yaml,
            tags: self.tags.clone(),
            doc_start: false,
            doc_end: false,
            at_next_document: false,
        };
        match self.yaml.version {
            Version::V1_1 => self.at_next_document = true,
            Version::V1_2 => {
                self.at_next_document = false;
                self.yaml = YamlDirective {
                    explicit: DEFAULT_YAML.explicit,
                    version: Version::V1_2,
                };
                self.tags = default_tags();
            }
        }
        res
    }

    /// `add(line, onError)`. `on_error` gets (offset in the line, message, is-warning). Returns `true` on success.
    pub fn add(&mut self, line: &str, on_error: &mut dyn FnMut(usize, String, bool)) -> bool {
        if self.at_next_document {
            self.yaml = YamlDirective {
                explicit: DEFAULT_YAML.explicit,
                version: Version::V1_1,
            };
            self.tags = default_tags();
            self.at_next_document = false;
        }
        let mut parts = trim(line).split([' ', '\t']).filter(|p| !p.is_empty());
        let name = parts.next().unwrap_or("");
        let parts: Vec<&str> = parts.collect();
        match name {
            "%TAG" => {
                if parts.len() != 2 {
                    on_error(0, errors::TAG_DIRECTIVE_PARTS.to_owned(), false);
                    if parts.len() < 2 {
                        return false;
                    }
                }
                let (handle, prefix) = (parts[0], parts[1]);
                if let Some(e) = self.tags.iter_mut().find(|(h, _)| h == handle) {
                    prefix.clone_into(&mut e.1);
                } else {
                    self.tags.push((handle.to_owned(), prefix.to_owned()));
                }
                true
            }
            "%YAML" => {
                self.yaml.explicit = true;
                if parts.len() != 1 {
                    on_error(0, errors::YAML_DIRECTIVE_PARTS.to_owned(), false);
                    return false;
                }
                match parts[0] {
                    "1.1" => {
                        self.yaml.version = Version::V1_1;
                        true
                    }
                    "1.2" => {
                        self.yaml.version = Version::V1_2;
                        true
                    }
                    version => {
                        let valid = version.split_once('.').is_some_and(|(a, b)| {
                            !a.is_empty()
                                && !b.is_empty()
                                && a.bytes().all(|c| c.is_ascii_digit())
                                && b.bytes().all(|c| c.is_ascii_digit())
                        });
                        on_error(6, errors::unsupported_yaml_version(version), valid);
                        false
                    }
                }
            }
            _ => {
                on_error(0, errors::unknown_directive(name), true);
                false
            }
        }
    }

    /// `tagName(source, onError)`: resolves a tag through the `%TAG` handles. `None` when unresolvable.
    pub fn tag_name(&self, source: &str, on_error: &mut dyn FnMut(String)) -> Option<String> {
        if source == "!" {
            return Some("!".to_owned());
        }
        if !source.starts_with('!') {
            on_error(errors::not_a_valid_tag(source));
            return None;
        }
        if source.as_bytes().get(1) == Some(&b'<') {
            // source.slice(2, -1): the last UTF-16 unit goes. For an astral last character that leaves a lone
            // surrogate, which a Rust string cannot hold; U+FFFD stands in for it.
            let body = source.get(2..).unwrap_or("");
            let mut verbatim = String::new();
            if let Some(last) = body.chars().next_back() {
                verbatim.push_str(&body[..body.len() - last.len_utf8()]);
                if last.len_utf8() == 4 {
                    verbatim.push('\u{fffd}');
                }
            }
            if verbatim == "!" || verbatim == "!!" {
                on_error(errors::verbatim_tag_invalid(source));
                return None;
            }
            if !source.ends_with('>') {
                on_error(errors::VERBATIM_TAG_END.to_owned());
            }
            return Some(verbatim);
        }
        // source.match(/^(.*!)([^!]*)$/s): the handle runs to the last "!"
        let bang = source.rfind('!').unwrap_or(0);
        let (handle, suffix) = source.split_at(bang + 1);
        if suffix.is_empty() {
            on_error(errors::tag_without_suffix(source));
        }
        let prefix = self
            .tags
            .iter()
            .find(|(h, _)| h == handle)
            .map(|(_, p)| p.as_str());
        if let Some(prefix) = prefix.filter(|p| !p.is_empty()) {
            if let Ok(s) = decode_uri_component(suffix) {
                return Some(format!("{prefix}{s}"));
            }
            on_error(errors::URI_MALFORMED.to_owned());
            return None;
        }
        if handle == "!" {
            return Some(source.to_owned()); // local tag
        }
        on_error(errors::tag_handle_unresolved(source));
        None
    }

    /// `tagString(tag)`: the printable form of a resolved tag.
    #[must_use]
    pub fn tag_string(&self, tag: &str) -> String {
        for (handle, prefix) in &self.tags {
            if let Some(rest) = tag.strip_prefix(prefix.as_str()) {
                let mut out = handle.clone();
                for c in rest.chars() {
                    match c {
                        '!' => out.push_str("%21"),
                        ',' => out.push_str("%2C"),
                        '[' => out.push_str("%5B"),
                        ']' => out.push_str("%5D"),
                        '{' => out.push_str("%7B"),
                        '}' => out.push_str("%7D"),
                        c => out.push(c),
                    }
                }
                return out;
            }
        }
        if tag.starts_with('!') {
            tag.to_owned()
        } else {
            format!("!<{tag}>")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(d: &Directives, src: &str) -> (Option<String>, Vec<String>) {
        let mut errs = Vec::new();
        let n = d.tag_name(src, &mut |m| errs.push(m));
        (n, errs)
    }

    #[test]
    fn tag_resolution() {
        let mut d = Directives::new(Version::V1_2);
        assert_eq!(
            name(&d, "!!str").0.as_deref(),
            Some("tag:yaml.org,2002:str")
        );
        assert_eq!(name(&d, "!local").0.as_deref(), Some("!local"));
        assert_eq!(name(&d, "!<tag:x>").0.as_deref(), Some("tag:x"));
        assert_eq!(name(&d, "!e!x").1, vec!["Could not resolve tag: !e!x"]);
        assert_eq!(name(&d, "!!a%zz").1, vec!["URIError: URI malformed"]);
        assert!(d.add("%TAG !e! tag:e,2000:", &mut |_, _, _| {}));
        assert_eq!(name(&d, "!e!a%20b").0.as_deref(), Some("tag:e,2000:a b"));
        assert_eq!(d.tag_string("tag:yaml.org,2002:str"), "!!str");
    }

    #[test]
    fn yaml_directive_versions() {
        let mut d = Directives::new(Version::V1_2);
        let mut got = Vec::new();
        assert!(!d.add("%YAML 1.3", &mut |o, m, w| got.push((o, m, w))));
        assert!(!d.add("%YAML x", &mut |o, m, w| got.push((o, m, w))));
        assert_eq!(got[0], (6, "Unsupported YAML version 1.3".to_owned(), true));
        assert_eq!(got[1], (6, "Unsupported YAML version x".to_owned(), false));
    }
}
