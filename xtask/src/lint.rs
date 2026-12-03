//! `cargo xtask lint`: deterministic repository checks that used to be manual reviews.
//! Every error is one line: `file:line: what is wrong; how to fix`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const LSP_PREFIXES: [&str; 5] = ["textDocument/", "workspace/", "window/", "client/", "$/"];

pub fn run() -> ExitCode {
    if check() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in the workspace root")
        .to_path_buf()
}

/// Runs every check, prints the errors, returns true when there are none.
pub fn check() -> bool {
    println!("$ cargo xtask lint");
    let root = root();
    let mut errors = Vec::new();
    deps_table(&root, &mut errors);
    differences_tests(&root, &mut errors);
    lsp_method_literals(&root, &mut errors);
    stale_change_paths(&root, &mut errors);
    actions_pinned(&root, &mut errors);
    no_test_requests_in_release(&root, &mut errors);
    let skipped = optional_tools(&root, &mut errors);
    for error in &errors {
        eprintln!("{error}");
    }
    if !skipped.is_empty() {
        println!(
            "skipped {}: not installed (CI runs them)",
            skipped.join("/")
        );
    }
    if errors.is_empty() {
        println!("lint: ok");
    }
    errors.is_empty()
}

fn read(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap_or_default()
}

/// Files below `dir` (relative to `root`) with the extension, sorted, as relative `/` paths.
fn walk(root: &Path, dir: &str, ext: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = fs::read_dir(root.join(&current)) else {
            continue;
        };
        for entry in entries.flatten() {
            let rel = format!("{current}/{}", entry.file_name().to_string_lossy());
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => stack.push(rel),
                Ok(kind) if kind.is_file() && rel.ends_with(ext) => out.push(rel),
                _ => {}
            }
        }
    }
    out.sort();
    out
}

fn cargo_tomls(root: &Path) -> Vec<String> {
    let mut out = vec!["Cargo.toml".to_owned(), "xtask/Cargo.toml".to_owned()];
    if let Ok(entries) = fs::read_dir(root.join("crates")) {
        for entry in entries.flatten() {
            out.push(format!(
                "crates/{}/Cargo.toml",
                entry.file_name().to_string_lossy()
            ));
        }
    }
    out.retain(|p| root.join(p).is_file());
    out.sort();
    out
}

// ---- 1. dependencies table

/// One `name = value` line of a manifest: (line number, section, name, value).
type Entry = (usize, String, String, String);

fn toml_entries(text: &str) -> Vec<Entry> {
    let mut section = String::new();
    let mut out = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if let Some(header) = line.strip_prefix('[') {
            header.trim_end_matches(']').trim().clone_into(&mut section);
        } else if let Some((key, value)) = line.split_once('=') {
            let key = key.trim();
            let name = key.split('.').next().unwrap_or(key).trim();
            let value = if key.contains('.') {
                format!("{} = {}", &key[name.len() + 1..], value.trim())
            } else {
                value.trim().to_owned()
            };
            if !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                out.push((index + 1, section.clone(), name.to_owned(), value));
            }
        }
    }
    out
}

/// Backticked names in the first column of the "## Dependencies" table.
fn deps_table_names(markdown: &str) -> Vec<String> {
    let mut in_section = false;
    let mut names = Vec::new();
    for line in markdown.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            in_section = title.trim() == "Dependencies";
        } else if in_section && line.starts_with('|') {
            let first = line.split('|').nth(1).unwrap_or("");
            names.extend(backticked(first).into_iter().map(str::to_owned));
        }
    }
    names
}

fn backticked(text: &str) -> Vec<&str> {
    text.split('`').skip(1).step_by(2).collect()
}

fn is_dependency_section(section: &str) -> bool {
    if section.starts_with("workspace.") {
        return false;
    }
    ["dependencies", "dev-dependencies", "build-dependencies"]
        .iter()
        .any(|kind| section == *kind || section.ends_with(&format!(".{kind}")))
}

/// `[dependencies.foo]` (or dev-/build-, or under a target): the dependency name, so lint can
/// refuse a form its line parser does not understand instead of silently skipping it.
fn dependency_table_form(section: &str) -> Option<&str> {
    if section.starts_with("workspace.") {
        return None;
    }
    let (head, name) = section.rsplit_once('.')?;
    ["dependencies", "dev-dependencies", "build-dependencies"]
        .iter()
        .any(|kind| head == *kind || head.ends_with(&format!(".{kind}")))
        .then_some(name)
}

fn deps_table(root: &Path, errors: &mut Vec<String>) {
    let documented = deps_table_names(&read(root, "docs/ARCHITECTURE.md"));
    for (line, section, name, _) in toml_entries(&read(root, "Cargo.toml")) {
        if section == "workspace.dependencies"
            && !name.starts_with("oxyaml_")
            && !documented.contains(&name)
        {
            errors.push(format!(
                "Cargo.toml:{line}: dependency `{name}` is not in the docs/ARCHITECTURE.md Dependencies table; add a row with `{name}` in its first column"
            ));
        }
    }
    for rel in cargo_tomls(root) {
        for (line, section, name, value) in toml_entries(&read(root, &rel)) {
            if let Some(table) = dependency_table_form(&section) {
                errors.push(format!(
                    "{rel}:{line}: [{section}] table form is not checked by lint; write `{table}.workspace = true` under [dependencies] instead"
                ));
            } else if is_dependency_section(&section) && !value.contains("workspace = true") {
                errors.push(format!(
                    "{rel}:{line}: dependency `{name}` has its own version; move it to [workspace.dependencies] in Cargo.toml and write `{name}.workspace = true`"
                ));
            }
        }
    }
}

// ---- 2. DIFFERENCES.md tests

#[derive(Debug, PartialEq, Eq)]
struct DiffRow {
    line: usize,
    module: String,
    function: String,
    planned: bool,
    milestone: Option<char>,
}

fn differences_rows(markdown: &str) -> Vec<DiffRow> {
    let mut rows = Vec::new();
    for (index, line) in markdown.lines().enumerate() {
        let cells: Vec<&str> = line.split('|').collect();
        let numbered = cells.get(1).is_some_and(|c| {
            !c.trim().is_empty() && c.trim().chars().all(|ch| ch.is_ascii_digit())
        });
        if !line.starts_with('|') || !numbered || cells.len() < 3 {
            continue;
        }
        let test = cells[cells.len() - 2].trim();
        let Some((module, function)) = backticked(test)
            .first()
            .and_then(|name| name.split_once("::"))
        else {
            continue;
        };
        let milestone = test
            .find("(M")
            .and_then(|at| test[at + 2..].chars().next().filter(char::is_ascii_digit));
        rows.push(DiffRow {
            line: index + 1,
            module: module.to_owned(),
            function: function.to_owned(),
            planned: test.starts_with("test:"),
            milestone,
        });
    }
    rows
}

fn differences_tests(root: &Path, errors: &mut Vec<String>) {
    let archive: Vec<String> = fs::read_dir(root.join("openspec/changes/archive"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let mut tests = walk(root, "crates", ".rs");
    tests.extend(walk(root, "tests", ".rs"));
    for row in differences_rows(&read(root, "docs/DIFFERENCES.md")) {
        let at = format!("docs/DIFFERENCES.md:{}", row.line);
        if row.planned {
            if let Some(x) = row.milestone
                && archive.iter().any(|name| name.contains(&format!("-m{x}-")))
            {
                errors.push(format!(
                    "{at}: planned test for archived milestone M{x}; write `{}::{}` and drop the `test:` prefix",
                    row.module, row.function
                ));
            }
            continue;
        }
        let test_path = format!("tests/{}.rs", row.module);
        let suffix = format!("/{test_path}");
        let needle = format!("fn {}(", row.function);
        let found = tests
            .iter()
            .filter(|p| *p == &test_path || p.ends_with(&suffix))
            .any(|p| read(root, p).contains(&needle));
        if !found {
            errors.push(format!(
                "{at}: test `{}::{}` not found in {test_path} or crates/*/{test_path}; fix the name or add `test:` while it is planned",
                row.module, row.function
            ));
        }
    }
}

// ---- 3. LSP method literals

/// The first string literal that starts with an LSP method prefix, if the line is code.
fn lsp_literal(line: &str) -> Option<&str> {
    if line.trim_start().starts_with("//") {
        return None;
    }
    LSP_PREFIXES.iter().find_map(|prefix| {
        let at = line.find(&format!("\"{prefix}"))?;
        Some(&line[at + 1..at + 1 + prefix.len()])
    })
}

fn lsp_method_literals(root: &Path, errors: &mut Vec<String>) {
    let mut files = walk(root, "crates", ".rs");
    files.extend(walk(root, "src", ".rs"));
    for rel in files {
        if !rel.starts_with("src/") && !rel.contains("/src/") {
            continue;
        }
        for (index, line) in read(root, &rel).lines().enumerate() {
            if let Some(prefix) = lsp_literal(line) {
                errors.push(format!(
                    "{rel}:{}: string literal \"{prefix}...\"; use the gen-lsp-types enum or constant instead of a method name literal",
                    index + 1
                ));
            }
        }
    }
}

// ---- 4. stale change paths

/// Names after `openspec/changes/` in a line (skips `archive` and placeholders like `<name>`).
fn change_names(line: &str) -> Vec<&str> {
    const MARK: &str = "openspec/changes/";
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find(MARK) {
        rest = &rest[at + MARK.len()..];
        let end = rest
            .find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
            .unwrap_or(rest.len());
        let name = &rest[..end];
        if !name.is_empty() && name != "archive" {
            out.push(name);
        }
    }
    out
}

fn stale_change_paths(root: &Path, errors: &mut Vec<String>) {
    let listing = Command::new("git")
        .args(["ls-files", "*.md"])
        .current_dir(root)
        .output();
    let Ok(listing) = listing else {
        errors.push("git ls-files failed; install git".to_owned());
        return;
    };
    for rel in String::from_utf8_lossy(&listing.stdout).lines() {
        if rel.starts_with("openspec/changes/archive/") {
            continue;
        }
        for (index, line) in read(root, rel).lines().enumerate() {
            for name in change_names(line) {
                if !root.join("openspec/changes").join(name).is_dir() {
                    errors.push(format!(
                        "{rel}:{}: `openspec/changes/{name}` does not exist; it was archived or renamed, point at openspec/changes/archive/<date>-{name} or remove the reference",
                        index + 1
                    ));
                }
            }
        }
    }
}

// ---- 5. pinned actions

/// The reference of a `uses:` line, if the line is one.
fn uses_ref(line: &str) -> Option<&str> {
    let trimmed = line.trim_start().trim_start_matches("- ").trim_start();
    let value = trimmed.strip_prefix("uses:")?;
    Some(
        value
            .split('#')
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches(['"', '\'']),
    )
}

fn is_pinned(reference: &str) -> bool {
    if reference.starts_with("./") {
        return true;
    }
    let Some((action, sha)) = reference.split_once('@') else {
        return false;
    };
    action.contains('/')
        && sha.len() == 40
        && sha
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

fn actions_pinned(root: &Path, errors: &mut Vec<String>) {
    let mut files = walk(root, ".github/workflows", ".yml");
    files.extend(walk(root, ".github/workflows", ".yaml"));
    files.extend(["action.yml".to_owned(), "action.yaml".to_owned()]);
    for rel in files {
        for (index, line) in read(root, &rel).lines().enumerate() {
            if let Some(reference) = uses_ref(line)
                && !is_pinned(reference)
            {
                errors.push(format!(
                    "{rel}:{}: `uses: {reference}` is not pinned; use owner/repo@<40-hex commit sha> # vX.Y.Z",
                    index + 1
                ));
            }
        }
    }
}

// ---- 6. release feature set

fn no_test_requests_in_release(root: &Path, errors: &mut Vec<String>) {
    let output = Command::new(env!("CARGO"))
        .args(["tree", "-p", "oxyaml", "-e", "normal,features", "--locked"])
        .current_dir(root)
        .output();
    match output {
        Ok(out) if out.status.success() => {
            if String::from_utf8_lossy(&out.stdout).contains("test-requests") {
                errors.push(
                    "Cargo.toml:1: `test-requests` is enabled in the release build; enable it only through a dev-dependency".to_owned(),
                );
            }
        }
        Ok(out) => errors.push(format!(
            "Cargo.toml:1: cargo tree failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )),
        Err(e) => errors.push(format!("Cargo.toml:1: cannot run cargo tree: {e}")),
    }
}

// ---- 7. optional tools

fn succeeds(root: &Path, program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .current_dir(root)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Runs typos and cargo-deny when installed; returns the names of the ones it skipped.
fn optional_tools(root: &Path, errors: &mut Vec<String>) -> Vec<&'static str> {
    let mut skipped = Vec::new();
    if succeeds(root, "typos", &["--version"]) {
        if !succeeds(root, "typos", &[]) {
            errors.push(
                "typos found misspellings; run `typos` and fix them or extend _typos.toml:1"
                    .to_owned(),
            );
        }
    } else {
        skipped.push("typos");
    }
    if succeeds(root, env!("CARGO"), &["deny", "--version"]) {
        if !succeeds(root, env!("CARGO"), &["deny", "check"]) {
            errors.push("deny.toml:1: `cargo deny check` failed; run it and fix the advisory, license or ban".to_owned());
        }
    } else {
        skipped.push("cargo-deny");
    }
    skipped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deps_table_collects_every_backticked_name_of_the_first_column() {
        let md = "## Other\n| `no` | x |\n## Dependencies\n| Crate | Why |\n|---|---|\n| `a` | `not-me` |\n| `b`, `c-d` | y |\n## Next\n| `e` | z |\n";
        assert_eq!(deps_table_names(md), ["a", "b", "c-d"]);
    }

    #[test]
    fn toml_entries_read_sections_names_and_workspace_flags() {
        let text = "[dependencies]\na.workspace = true\nb = { workspace = true, features = [\"x\"] } # c\nc = \"1\"\n";
        let entries = toml_entries(text);
        let by = |n: &str| entries.iter().find(|e| e.2 == n).unwrap().3.clone();
        assert!(by("a").contains("workspace = true"));
        assert!(by("b").contains("workspace = true"));
        assert!(!by("c").contains("workspace"));
        assert_eq!(entries[2].0, 4);
        assert!(is_dependency_section("target.'cfg(unix)'.dev-dependencies"));
        assert!(!is_dependency_section("workspace.dependencies"));
    }

    #[test]
    fn differences_rows_parse_module_function_state_and_milestone() {
        let md = "| # | Area | Test |\n|---|---|---|\n| 1 | a | b | `m::f` (M0 5.4) |\n| 2 | a | b | test: `d::g` (M1 2.2) |\n";
        let rows = differences_rows(md);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            (rows[0].module.as_str(), rows[0].function.as_str()),
            ("m", "f")
        );
        assert!(!rows[0].planned && rows[1].planned);
        assert_eq!(rows[1].milestone, Some('1'));
        assert_eq!(rows[1].line, 4);
    }

    #[test]
    fn uses_lines_are_parsed_and_pinning_is_checked() {
        let sha = "3d3c42e5aac5ba805825da76410c181273ba90b1";
        let line = format!("      - uses: actions/checkout@{sha} # v7");
        assert_eq!(
            uses_ref(&line),
            Some(format!("actions/checkout@{sha}").as_str())
        );
        assert!(is_pinned(&format!("actions/checkout@{sha}")));
        assert!(!is_pinned("actions/checkout@v4"));
        assert!(!is_pinned(
            "actions/checkout@3D3c42e5aac5ba805825da76410c181273ba90b1"
        ));
        assert!(is_pinned("./.github/actions/x"));
        assert_eq!(uses_ref("      - run: cargo test"), None);
    }

    #[test]
    fn lsp_literals_are_found_in_code_not_in_comments() {
        assert_eq!(
            lsp_literal("let m = \"textDocument/hover\";"),
            Some("textDocument/")
        );
        assert_eq!(lsp_literal("f(\"$/cancelRequest\")"), Some("$/"));
        assert_eq!(lsp_literal("    // \"window/logMessage\""), None);
        assert_eq!(lsp_literal("let s = \"a textDocument/b\";"), None);
    }

    #[test]
    fn change_names_skip_archive_and_placeholders() {
        let line = "see openspec/changes/m1-syntax and openspec/changes/archive/x and openspec/changes/<name>/";
        assert_eq!(change_names(line), ["m1-syntax"]);
    }
}
