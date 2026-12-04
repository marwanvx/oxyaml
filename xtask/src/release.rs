//! Synchronize the version fields used to build and install a release.

use std::fs;
use std::ops::Range;
use std::path::Path;
use std::process::{Command, ExitCode};

const CARGO: &str = "Cargo.toml";
const LOCKFILE: &str = "Cargo.lock";
const CHANGELOGS: &[(&str, &str, &str)] = &[
    ("CHANGELOG.md", "## ", ""),
    ("editors/vscode/CHANGELOG.md", "## [", "]"),
];
const FILES: &[(&str, Fields)] = &[
    (CARGO, Fields::toml("[workspace.package]")),
    ("editors/vscode/package.json", Fields::Json(&["/version"])),
    (
        "editors/vscode/package-lock.json",
        Fields::Json(&["/version", "/packages//version"]),
    ),
    ("editors/zed/Cargo.toml", Fields::toml("[package]")),
    ("editors/zed/Cargo.lock", Fields::LockPackage("zed_oxyaml")),
    ("editors/zed/extension.toml", Fields::toml("")),
    (
        "editors/claude-code/.claude-plugin/plugin.json",
        Fields::Json(&["/version"]),
    ),
    (
        "tools/release/pre-commit-mirror/pyproject.toml",
        Fields::toml("[project]"),
    ),
    (
        "tools/release/pre-commit-mirror/.pre-commit-hooks.yaml",
        Fields::Text(None, &[("    - oxyaml==", "")]),
    ),
    (
        "tools/release/pre-commit-mirror/README.md",
        Fields::Text(None, &[("    rev: v", "")]),
    ),
    (
        "README.md",
        Fields::Text(
            None,
            &[
                ("https://github.com/marwanvx/oxyaml --tag v", " oxyaml"),
                ("    rev: v", ""),
            ],
        ),
    ),
];

#[derive(Clone, Copy)]
enum Fields {
    Json(&'static [&'static str]),
    LockPackage(&'static str),
    Text(
        Option<&'static str>,
        &'static [(&'static str, &'static str)],
    ),
}

impl Fields {
    const fn toml(section: &'static str) -> Self {
        Self::Text(Some(section), &[("version = \"", "\"")])
    }

    fn edit(self, text: &str, version: &str) -> Result<(String, Vec<String>), String> {
        match self {
            Self::Json(paths) => update_json(text, paths, version),
            Self::LockPackage(name) => edit_lock_package(text, name, version),
            Self::Text(section, pins) => {
                let mut updated = text.to_owned();
                let mut versions = Vec::new();
                for (prefix, suffix) in pins {
                    let range = locate(&updated, section, prefix, suffix)?;
                    versions.push(updated[range.clone()].to_owned());
                    updated.replace_range(range, version);
                }
                Ok((updated, versions))
            }
        }
    }
}

fn locate(
    text: &str,
    section: Option<&str>,
    prefix: &str,
    suffix: &str,
) -> Result<Range<usize>, String> {
    let mut current = "";
    let mut offset = 0;
    let mut matches = Vec::new();
    for raw in text.split_inclusive('\n') {
        let line = raw.trim_end();
        if line.trim_start().starts_with('[') {
            current = line.split('#').next().unwrap_or("").trim();
        }
        if let Some((before, rest)) = line.split_once(prefix)
            && section.is_none_or(|name| current == name && before.trim().is_empty())
            && let Some(value) = if suffix.is_empty() {
                Some(rest)
            } else {
                rest.split_once(suffix).map(|(value, _)| value)
            }
        {
            let start = offset + before.len() + prefix.len();
            matches.push(start..start + value.len());
        }
        offset += raw.len();
    }
    if let [range] = matches.as_slice() {
        Ok(range.clone())
    } else {
        Err(format!(
            "expected one version field matching {prefix:?}, found {}",
            matches.len()
        ))
    }
}

fn update_json(text: &str, paths: &[&str], version: &str) -> Result<(String, Vec<String>), String> {
    let mut json: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let mut versions = Vec::new();
    for path in paths {
        let value = json
            .pointer_mut(path)
            .ok_or_else(|| format!("missing {path}"))?;
        let previous = value
            .as_str()
            .ok_or_else(|| format!("expected a string at {path}"))?;
        versions.push(previous.to_owned());
        *value = version.into();
    }
    let updated = if versions.iter().all(|old| old == version) {
        text.to_owned()
    } else {
        let formatted = serde_json::to_string_pretty(&json).map_err(|e| e.to_string())?;
        if text.contains("\r\n") {
            format!("{formatted}\n").replace('\n', "\r\n")
        } else {
            format!("{formatted}\n")
        }
    };
    Ok((updated, versions))
}

fn has_heading(text: &str, heading: &str) -> bool {
    text.lines().any(|line| line.trim_end() == heading)
}

fn changelog(text: &str, heading: &str) -> String {
    if has_heading(text, heading) {
        return text.to_owned();
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    if let Some(index) = text.find("\n## ") {
        let (intro, history) = text.split_at(index + 1);
        format!("{intro}{heading}{newline}{newline}{history}")
    } else {
        format!("{}{newline}{newline}{heading}{newline}", text.trim_end())
    }
}

fn read(root: &Path, file: &str) -> Result<String, String> {
    fs::read_to_string(root.join(file)).map_err(|e| format!("{file}: {e}"))
}

fn workspace_version(root: &Path) -> Result<String, String> {
    let text = read(root, CARGO)?;
    let range = locate(&text, Some("[workspace.package]"), "version = \"", "\"")
        .map_err(|e| format!("{CARGO}: {e}"))?;
    Ok(text[range].to_owned())
}

fn version_mismatches(file: &str, versions: Vec<String>, expected: &str) -> Vec<String> {
    versions
        .into_iter()
        .filter(|version| version != expected)
        .map(|version| {
            format!("{file}: version {version} disagrees with Cargo.toml (expected {expected})")
        })
        .collect()
}

pub fn check(root: &Path, errors: &mut Vec<String>) {
    let expected = match workspace_version(root) {
        Ok(version) => version,
        Err(error) => {
            errors.push(error);
            return;
        }
    };
    for &(file, fields) in &FILES[1..] {
        match read(root, file).and_then(|text| {
            fields
                .edit(&text, &expected)
                .map_err(|e| format!("{file}: {e}"))
        }) {
            Ok((_, versions)) => errors.extend(version_mismatches(file, versions, &expected)),
            Err(error) => errors.push(error),
        }
    }
    if let Err(error) = check_lock(root, LOCKFILE, &expected, errors) {
        errors.push(error);
    }
    for &(file, prefix, suffix) in CHANGELOGS {
        let heading = format!("{prefix}{expected}{suffix}");
        match read(root, file) {
            Ok(text) if !has_heading(&text, &heading) => {
                errors.push(format!("{file}: missing release heading {heading}"));
            }
            Ok(_) => {}
            Err(error) => errors.push(error),
        }
    }
}

fn edit_lock_package(
    text: &str,
    name: &str,
    version: &str,
) -> Result<(String, Vec<String>), String> {
    let name_line = format!("name = \"{name}\"");
    let mut offset = 0;
    let mut positions = Vec::new();
    for block in text.split_inclusive("[[package]]") {
        if block.lines().any(|line| line == name_line)
            && !block.lines().any(|line| line.starts_with("source = "))
        {
            let range = locate(block, None, "version = \"", "\"")?;
            positions.push(offset + range.start..offset + range.end);
        }
        offset += block.len();
    }
    let [range] = positions.as_slice() else {
        return Err(format!(
            "expected one local {name} package entry, found {}",
            positions.len()
        ));
    };
    let previous = text[range.clone()].to_owned();
    let mut updated = text.to_owned();
    updated.replace_range(range.clone(), version);
    Ok((updated, vec![previous]))
}

fn check_lock(
    root: &Path,
    file: &str,
    expected: &str,
    errors: &mut Vec<String>,
) -> Result<(), String> {
    let lock: toml::Table =
        toml::from_str(&read(root, file)?).map_err(|e| format!("{file}: {e}"))?;
    let packages = lock
        .get("package")
        .and_then(toml::Value::as_array)
        .ok_or_else(|| format!("{file}: missing package entries"))?;
    let local: Vec<_> = packages
        .iter()
        .filter(|package| package.get("source").is_none())
        .collect();
    if local.is_empty() {
        return Err(format!("{file}: missing workspace package entries"));
    }
    for package in local {
        let name = package
            .get("name")
            .and_then(toml::Value::as_str)
            .unwrap_or("<unknown>");
        let version = package.get("version").and_then(toml::Value::as_str);
        if version != Some(expected) {
            let found = version.unwrap_or("<missing>");
            errors.push(format!(
                "{file}: {name} version {found} disagrees with Cargo.toml (expected {expected})"
            ));
        }
    }
    Ok(())
}

struct Edit {
    file: &'static str,
    before: String,
    after: String,
}

fn release_edits(root: &Path, version: &str) -> Result<Vec<Edit>, String> {
    let mut edits = Vec::new();
    for &(file, fields) in FILES {
        let before = read(root, file)?;
        let (after, _) = fields
            .edit(&before, version)
            .map_err(|e| format!("{file}: {e}"))?;
        edits.push(Edit {
            file,
            before,
            after,
        });
    }
    for &(file, prefix, suffix) in CHANGELOGS {
        let before = read(root, file)?;
        let after = changelog(&before, &format!("{prefix}{version}{suffix}"));
        edits.push(Edit {
            file,
            before,
            after,
        });
    }
    edits.retain(|edit| edit.before != edit.after);
    Ok(edits)
}

fn bump(root: &Path, version: &str) -> Result<(), String> {
    let edits = release_edits(root, version)?;
    let lock_before = read(root, LOCKFILE)?;
    let result = (|| {
        for edit in &edits {
            fs::write(root.join(edit.file), &edit.after)
                .map_err(|e| format!("{}: {e}", edit.file))?;
        }
        let status = Command::new(env!("CARGO"))
            .args(["update", "-w", "--offline"])
            .current_dir(root)
            .status()
            .map_err(|e| format!("{LOCKFILE}: cannot run cargo update: {e}"))?;
        if !status.success() {
            return Err(format!(
                "{LOCKFILE}: cargo update -w --offline failed ({status})"
            ));
        }
        Ok(())
    })();
    if result.is_err() {
        let originals = edits.iter().map(|e| (e.file, &e.before));
        for (file, contents) in originals.chain([(LOCKFILE, &lock_before)]) {
            if let Err(error) = fs::write(root.join(file), contents) {
                eprintln!("{file}: could not restore original contents: {error}");
            }
        }
    }
    result
}

fn stable_version(version: &str) -> bool {
    let mut parts = version.split('.');
    parts.clone().count() == 3
        && parts.all(|part| {
            (part == "0" || !part.starts_with('0'))
                && part.bytes().all(|b| b.is_ascii_digit())
                && part.parse::<u64>().is_ok()
        })
}

pub fn run(root: &Path, args: &[String]) -> ExitCode {
    let [version] = args else {
        eprintln!("usage: cargo xtask release <X.Y.Z>");
        return ExitCode::FAILURE;
    };
    if !stable_version(version) {
        eprintln!("release version must be X.Y.Z with numeric components and no leading zeroes");
        return ExitCode::FAILURE;
    }
    if let Err(error) = bump(root, version) {
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }
    let paths = FILES
        .iter()
        .map(|(file, _)| *file)
        .chain([LOCKFILE])
        .chain(CHANGELOGS.iter().map(|(file, _, _)| *file))
        .collect::<Vec<_>>()
        .join(" ");
    println!("Fill in the changelog entries, then run:");
    println!("git add -- {paths}");
    println!("git commit -m \"chore(release): v{version}\"");
    println!("git push -u origin HEAD");
    println!("gh pr create");
    println!("\nAfter the release PR merges and CI passes on main:");
    println!("git fetch origin main");
    println!("git tag v{version} <merged-release-commit>");
    println!("git push origin v{version}");
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_changes_the_workspace_version_without_changing_rust_version() {
        let original = "[workspace.package]\nversion = \"1.0.0\"\nrust-version = \"1.100\"\n";
        let (updated, _) = Fields::toml("[workspace.package]")
            .edit(original, "1.2.3")
            .unwrap();
        assert_eq!(
            updated,
            "[workspace.package]\nversion = \"1.2.3\"\nrust-version = \"1.100\"\n"
        );
    }

    #[test]
    fn release_updates_only_the_root_npm_versions() {
        let paths = ["/version", "/packages//version"];
        let original = r#"{"version":"1.0.0","packages":{"":{"version":"1.0.0"},"node_modules/dep":{"version":"1.0.0"}}}"#;
        let (updated, _) = update_json(original, &paths, "1.2.3").unwrap();
        let updated: serde_json::Value = serde_json::from_str(&updated).unwrap();
        assert_eq!(updated["version"], "1.2.3");
        assert_eq!(updated["packages"][""]["version"], "1.2.3");
        assert_eq!(updated["packages"]["node_modules/dep"]["version"], "1.0.0");
    }

    #[test]
    fn release_inserts_a_changelog_heading_once() {
        let original = "# Changelog\n\nIntro\n\n## [1.0.0]\n\nNotes\n";
        let updated = changelog(original, "## [1.2.3]");
        assert_eq!(
            updated,
            "# Changelog\n\nIntro\n\n## [1.2.3]\n\n## [1.0.0]\n\nNotes\n"
        );
        assert_eq!(changelog(&updated, "## [1.2.3]"), updated);
    }

    #[test]
    fn lint_reports_a_stale_npm_root_package_version() {
        let file = "editors/vscode/package-lock.json";
        let root =
            std::env::temp_dir().join(format!("oxyaml-xtask-release-lint-{}", std::process::id()));
        fs::create_dir_all(root.join("editors/vscode")).unwrap();
        fs::write(
            root.join(CARGO),
            "[workspace.package]\nversion = \"1.0.0\"\n",
        )
        .unwrap();
        fs::write(
            root.join(file),
            r#"{"version":"1.0.0","packages":{"":{"version":"0.0.0"}}}"#,
        )
        .unwrap();
        let mut errors = Vec::new();
        check(&root, &mut errors);
        fs::remove_dir_all(&root).unwrap();
        let expected = "editors/vscode/package-lock.json: version 0.0.0 disagrees with Cargo.toml (expected 1.0.0)";
        assert!(errors.iter().any(|error| error == expected), "{errors:?}");
    }
}
