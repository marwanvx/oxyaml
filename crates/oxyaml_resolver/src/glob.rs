//! yls's `FilePatternAssociation` (`yamlSchemaService.js`): `fileMatch` globs matched with picomatch (`noglobstar: false`,
//! `dot: false`) against the document URI, after a `**/` prefix.
//!
//! shortcut: no extglobs, brace ranges or optional trailing slash after `*`, add them when a corpus pattern needs one.

use std::sync::OnceLock;

use fancy_regex::Regex;

/// `**/` at the start: any prefix ending in a slash whose segments do not start with a dot.
const PREFIX: &str = r"(?:^|/|(?:(?:(?!(?:^|/)\.).)*?)/)";
/// `**` between two segments, with the slashes around it.
const GLOBSTAR_MIDDLE: &str = r"(?:/(?!\.)(?:(?:(?!(?:^|/)\.).)*?)/|/)";
/// `**` as the last segment.
const GLOBSTAR_LAST: &str = r"(?:/(?!\.)(?:(?:(?!(?:^|/)\.).)*?)|$)";
// Every brace alternative introduces a regex group. Bound translation before fancy-regex's own 64-group limit.
const MAX_BRACE_DEPTH: usize = 64;

/// The globs of one `yaml.schemas` entry.
#[derive(Debug)]
pub struct FilePatternAssociation {
    patterns: Box<[String]>,
    /// `None`: a pattern did not translate, so nothing matches (yls: the `catch` of the constructor).
    compiled: OnceLock<Option<CompiledPatterns>>,
}

type CompiledPatterns = (Vec<Regex>, Vec<Regex>);

impl FilePatternAssociation {
    /// `new FilePatternAssociation(pattern, undefined, uris)` (`yamlSchemaService.js`).
    #[must_use]
    pub fn new(patterns: &[String]) -> Self {
        Self {
            patterns: patterns.into(),
            compiled: OnceLock::new(),
        }
    }

    fn compile(&self) -> Option<CompiledPatterns> {
        let (mut positive, mut negative) = (Vec::new(), Vec::new());
        for pattern in &self.patterns {
            let (negated, rest) = match pattern.strip_prefix('!') {
                Some(rest) => (true, rest),
                None => (false, pattern.as_str()),
            };
            let rest = rest.strip_prefix('/').unwrap_or(rest);
            if rest.is_empty() {
                continue;
            }
            let regex = translate(&format!("**/{rest}"))?;
            if negated {
                &mut negative
            } else {
                &mut positive
            }
            .push(regex);
        }
        Some((positive, negative))
    }

    /// `matchesPattern(fileName)`: some positive glob matches and no negative one does.
    #[must_use]
    pub fn matches(&self, file_name: &str) -> bool {
        let compiled = self.compiled.get().or_else(|| {
            // Compile the whole association once a positive could match, since any invalid glob disables it.
            self.patterns
                .iter()
                .filter(|pattern| !pattern.starts_with('!'))
                .any(|pattern| {
                    let suffix = pattern
                        .rsplit(['/', '*', '?', '[', ']', '{', '}', '\\'])
                        .next()
                        .unwrap_or_default();
                    file_name.ends_with(suffix)
                })
                .then(|| self.compiled.get_or_init(|| self.compile()))
        });
        let Some(Some((positive, negative))) = compiled else {
            return false;
        };
        any_match(positive, file_name) && !any_match(negative, file_name)
    }
}

/// Kubernetes detection uses `utils/filePatternAssociation.js` instead of picomatch.
#[derive(Debug, Default)]
pub(crate) struct SimplePatterns(Vec<Regex>);

impl SimplePatterns {
    pub(crate) fn extend(&mut self, patterns: &[String]) {
        self.0.extend(patterns.iter().filter_map(|pattern| {
            let body: Vec<_> = pattern.split('*').map(fancy_regex::escape).collect();
            Regex::new(&format!("{}$", body.join(".*"))).ok()
        }));
    }

    pub(crate) fn matches(&self, file_name: &str) -> bool {
        any_match(&self.0, file_name)
    }
}

fn any_match(patterns: &[Regex], file_name: &str) -> bool {
    patterns
        .iter()
        .any(|regex| regex.is_match(file_name).unwrap_or(false))
}

/// Compiles an anchored glob pattern (relative to a base directory) against `/`-separated paths.
pub(crate) fn compile_anchored(pattern: &str) -> Option<Regex> {
    let mut segments: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
    while segments.first() == Some(&"**") && segments.get(1) == Some(&"**") {
        segments.remove(0);
    }
    if segments.is_empty() {
        return None;
    }
    let mut out = String::new();
    let mut slash_written = true;
    let last = segments.len() - 1;
    for (i, segment) in segments.iter().enumerate() {
        if *segment == "**" {
            if i == 0 && last == 0 {
                out.push_str(r"(?!\.)(?:(?:(?!(?:^|/)\.).)*?)");
            } else if i == 0 {
                out.push_str(PREFIX);
            } else if i == last {
                out.push_str(GLOBSTAR_LAST);
            } else {
                out.push_str(GLOBSTAR_MIDDLE);
            }
            slash_written = true;
            continue;
        }
        if !slash_written {
            out.push('/');
        }
        segment_regex(segment, &mut out)?;
        slash_written = false;
    }
    Regex::new(&format!("^(?:{out})$")).ok()
}

/// A picomatch glob (starting with `**/`) as an anchored regular expression.
fn translate(glob: &str) -> Option<Regex> {
    let mut segments: Vec<&str> = glob.split('/').skip(1).collect();
    // `**/**/x` is `**/x`
    while segments.first() == Some(&"**") && segments.len() > 1 {
        segments.remove(0);
    }
    let mut out = String::from(PREFIX);
    let mut slash_written = true;
    let last = segments.len().saturating_sub(1);
    for (i, segment) in segments.iter().enumerate() {
        if *segment == "**" {
            if i == last {
                out.push_str(GLOBSTAR_LAST);
            } else {
                out.push_str(GLOBSTAR_MIDDLE);
            }
            slash_written = true;
            continue;
        }
        if !slash_written {
            out.push('/');
        }
        segment_regex(segment, &mut out)?;
        slash_written = false;
    }
    Regex::new(&format!("^(?:{out})$")).ok()
}

/// One path segment: `*` and `?` never match a leading dot.
fn segment_regex(segment: &str, out: &mut String) -> Option<()> {
    fragment(
        &segment.chars().collect::<Vec<_>>(),
        true,
        MAX_BRACE_DEPTH,
        out,
    )
}

fn fragment(chars: &[char], mut at_start: bool, depth_left: usize, out: &mut String) -> Option<()> {
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '*' => {
                while chars.get(i + 1) == Some(&'*') {
                    i += 1;
                }
                if at_start {
                    out.push_str(r"(?!\.)(?=.)");
                }
                out.push_str("[^/]*?");
            }
            '?' => out.push_str(if at_start { r"[^./]" } else { "[^/]" }),
            '[' => match chars[i..].iter().position(|c| *c == ']') {
                Some(close) if close > 1 => {
                    let body: String = chars[i + 1..i + close].iter().collect();
                    out.push('[');
                    // picomatch 4 keeps the `!` of `[!a]` as a member of the class
                    out.push_str(&escape_class(&body));
                    out.push(']');
                    i += close;
                }
                _ => out.push_str(r"\["),
            },
            '{' => match alternatives(&chars[i..]) {
                Some((parts, used)) => {
                    let depth_left = depth_left.checked_sub(1)?;
                    out.push_str("(?:");
                    for (n, part) in parts.iter().enumerate() {
                        if n > 0 {
                            out.push('|');
                        }
                        fragment(part, at_start, depth_left, out)?;
                    }
                    out.push(')');
                    i += used;
                }
                None => out.push_str(r"\{"),
            },
            '\\' if i + 1 < chars.len() => {
                i += 1;
                out.push_str(&fancy_regex::escape(&chars[i].to_string()));
            }
            c => out.push_str(&fancy_regex::escape(&c.to_string())),
        }
        at_start = false;
        i += 1;
    }
    Some(())
}

fn escape_class(body: &str) -> String {
    body.replace('\\', r"\\").replace('[', r"\[")
}

/// The comma separated parts of the brace group at the start of `chars` and the index of its closing brace; `None`
/// when it is unclosed or has no comma (picomatch then keeps the braces as text).
fn alternatives(chars: &[char]) -> Option<(Vec<Vec<char>>, usize)> {
    let (mut depth, mut parts, mut current) = (0usize, Vec::new(), Vec::new());
    for (i, c) in chars.iter().enumerate() {
        match c {
            '{' => {
                depth += 1;
                if depth > 1 {
                    current.push(*c);
                }
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    parts.push(current);
                    return (parts.len() > 1).then_some((parts, i));
                }
                current.push(*c);
            }
            ',' if depth == 1 => parts.push(std::mem::take(&mut current)),
            _ => current.push(*c),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn globs(patterns: &[&str]) -> FilePatternAssociation {
        FilePatternAssociation::new(&patterns.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn unrelated_suffix_does_not_compile_globs() {
        let g = globs(&["*.special.yaml", "!secret.special.yaml"]);
        assert!(!g.matches("file:///work/default.yaml"));
        assert!(g.compiled.get().is_none());
        assert!(g.matches("file:///work/values.special.yaml"));
        assert!(!g.matches("file:///work/secret.special.yaml"));
    }

    #[test]
    fn a_pattern_matches_below_any_directory() {
        let g = globs(&["ci/*.yml"]);
        assert!(g.matches("file:///work/repo/ci/build.yml"));
        assert!(g.matches("file:///ci/build.yml"));
        assert!(!g.matches("file:///work/repo/ci/sub/build.yml"));
        assert!(!g.matches("file:///work/repo/ci/build.yaml"));
    }

    #[test]
    fn dotfolders_and_dotfiles_need_a_dot_in_the_pattern() {
        assert!(!globs(&["ci/*.yml"]).matches("file:///work/.hidden/ci/build.yml"));
        assert!(!globs(&["ci/*.yml"]).matches("file:///work/ci/.build.yml"));
        assert!(globs(&[".ci/*.yml"]).matches("file:///work/.ci/build.yml"));
        assert!(!globs(&["*.yml"]).matches("file:///work/.github/a.yml"));
        assert!(globs(&["**/a.yml"]).matches("file:///work/a.yml"));
        assert!(!globs(&["**/a.yml"]).matches("file:///work/.x/a.yml"));
    }

    #[test]
    fn negation_wins_and_a_leading_slash_is_dropped() {
        let g = globs(&["/ci/**", "!ci/skip/*"]);
        assert!(g.matches("file:///r/ci/a/b.yml"));
        assert!(!g.matches("file:///r/ci/skip/b.yml"));
        assert!(!globs(&["!a.yml"]).matches("file:///r/b.yml"));
    }

    #[test]
    fn classes_and_alternatives() {
        let g = globs(&["{a,b}/[xy].y?ml"]);
        assert!(g.matches("file:///r/a/x.yaml"));
        assert!(g.matches("file:///r/b/y.yaml"));
        assert!(!g.matches("file:///r/c/x.yaml"));
        assert!(!g.matches("file:///r/a/z.yaml"));
    }

    #[test]
    fn brace_depth_is_bounded_before_regex_compilation() {
        let depth = MAX_BRACE_DEPTH + 1;
        let pattern = format!("{}a{}", "{".repeat(depth), ",b}".repeat(depth));
        assert!(segment_regex(&pattern, &mut String::new()).is_none());
    }

    #[test]
    fn anchored_globs_match_relative_paths() {
        let shallow = compile_anchored("*.yaml").unwrap();
        assert!(shallow.is_match("cert.yaml").unwrap());
        assert!(!shallow.is_match("sub/cert.yaml").unwrap());
        assert!(!shallow.is_match(".hidden.yaml").unwrap());

        let deep = compile_anchored("crds/**/*.yaml").unwrap();
        assert!(deep.is_match("crds/cert.yaml").unwrap());
        assert!(deep.is_match("crds/sub/cert.yaml").unwrap());
        assert!(!deep.is_match("other/crds/cert.yaml").unwrap());

        let brace = compile_anchored("**/*.{yaml,yml}").unwrap();
        assert!(brace.is_match("a.yaml").unwrap());
        assert!(brace.is_match("crds/b.yml").unwrap());
        assert!(!brace.is_match(".git/b.yml").unwrap());
    }
}
