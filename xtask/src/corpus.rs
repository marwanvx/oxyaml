//! `cargo xtask corpus`: fetch the pinned corpus sources listed in tools/corpus/manifest.txt.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

struct Source {
    name: String,
    repo: String,
    sha: String,
    patterns: Vec<String>,
}

pub fn run() -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in the workspace root")
        .to_path_buf();
    match fetch_all(&root.join("tools/corpus")) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn parse_manifest(text: &str) -> Result<Vec<Source>, String> {
    let mut sources = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut words = line.split_whitespace().map(str::to_owned);
        let (Some(name), Some(repo), Some(sha)) = (words.next(), words.next(), words.next()) else {
            return Err(format!(
                "manifest line {}: expected name repo sha patterns",
                index + 1
            ));
        };
        let patterns: Vec<String> = words.collect();
        if patterns.is_empty() {
            return Err(format!("manifest line {}: no patterns", index + 1));
        }
        sources.push(Source {
            name,
            repo,
            sha,
            patterns,
        });
    }
    Ok(sources)
}

fn fetch_all(corpus: &Path) -> Result<(), String> {
    let manifest = corpus.join("manifest.txt");
    let text = fs::read_to_string(&manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let sources = parse_manifest(&text)?;
    let data = corpus.join("data");
    fs::create_dir_all(&data).map_err(|e| format!("{}: {e}", data.display()))?;

    // Remove data for sources that left the manifest.
    let entries = fs::read_dir(&data).map_err(|e| format!("{}: {e}", data.display()))?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !sources
            .iter()
            .any(|s| name.to_str() == Some(s.name.as_str()))
        {
            println!("{}: removed (not in manifest)", name.to_string_lossy());
            fs::remove_dir_all(entry.path())
                .map_err(|e| format!("{}: {e}", entry.path().display()))?;
        }
    }

    let results: Vec<Result<bool, String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = sources
            .iter()
            .map(|source| {
                let dir = data.join(&source.name);
                scope.spawn(move || sync(source, &dir))
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err("thread panicked".to_owned()))
            })
            .collect()
    });

    let mut failed = 0;
    let mut total = 0;
    let mut counts = Vec::new();
    for (source, result) in sources.iter().zip(&results) {
        match result {
            Ok(fetched) => {
                let status = if *fetched { "fetched" } else { "up to date" };
                println!("{}: {status}", source.name);
            }
            Err(message) => {
                failed += 1;
                eprintln!("{}: FAILED\n{message}", source.name);
            }
        }
    }
    println!();
    for source in &sources {
        let (count, files) = count_files(&data.join(&source.name));
        counts.push((source.name.clone(), files));
        total += count;
        println!("{:<20} {count:>6} yaml files", source.name);
    }
    println!("{:<20} {total:>6} yaml files", "total");
    if failed > 0 {
        return Err(format!("{failed} source(s) failed"));
    }
    check_counts(total, &counts)
}

/// Fewest YAML files the pinned corpus may hold; a silent sparse-checkout miss would shrink it.
const MIN_YAML_FILES: usize = 3_000;

/// Guards against an empty or half-fetched corpus. `counts` is (source, files of any kind).
fn check_counts(total_yaml: usize, counts: &[(String, usize)]) -> Result<(), String> {
    if let Some((name, _)) = counts.iter().find(|(_, files)| *files == 0) {
        return Err(format!(
            "tools/corpus/manifest.txt: source `{name}` fetched zero files; fix its patterns"
        ));
    }
    if total_yaml < MIN_YAML_FILES {
        return Err(format!(
            "tools/corpus/manifest.txt: only {total_yaml} yaml files (minimum {MIN_YAML_FILES}); a source or pattern lost files"
        ));
    }
    Ok(())
}

/// Brings one source to its pinned state. Returns true when it fetched, false when up to date.
fn sync(source: &Source, dir: &Path) -> Result<bool, String> {
    if is_current(source, dir) {
        return Ok(false);
    }
    if dir.exists() {
        fs::remove_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let url = format!("https://github.com/{}", source.repo);
    git(dir, &["init", "-q"])?;
    git(dir, &["remote", "add", "origin", &url])?;
    let mut sparse = vec!["sparse-checkout", "set", "--no-cone"];
    sparse.extend(source.patterns.iter().map(String::as_str));
    git(dir, &sparse)?;
    git(
        dir,
        &[
            "fetch",
            "-q",
            "--depth",
            "1",
            "--filter=blob:none",
            "origin",
            &source.sha,
        ],
    )?;
    git(dir, &["checkout", "-q", "FETCH_HEAD"])?;
    Ok(true)
}

fn is_current(source: &Source, dir: &Path) -> bool {
    let Ok(head) = git(dir, &["rev-parse", "HEAD"]) else {
        return false;
    };
    let Ok(sparse) = fs::read_to_string(dir.join(".git/info/sparse-checkout")) else {
        return false;
    };
    head.trim() == source.sha
        && sparse
            .lines()
            .eq(source.patterns.iter().map(String::as_str))
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .map_err(|e| format!("git {}: {e}", args.join(" ")))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// Returns (YAML files, all files) below `dir`, ignoring `.git`.
fn count_files(dir: &Path) -> (usize, usize) {
    let mut count = 0;
    let mut all = 0;
    let mut stack: Vec<PathBuf> = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if entry.file_name() != ".git" {
                    stack.push(path);
                }
            } else if kind.is_file() {
                all += 1;
                if path.extension().is_some_and(|e| e == "yaml" || e == "yml") {
                    count += 1;
                }
            }
        }
    }
    (count, all)
}

#[cfg(test)]
mod tests {
    use super::check_counts;

    #[test]
    fn guard_accepts_a_healthy_corpus() {
        assert!(check_counts(4_000, &[("a".to_owned(), 5)]).is_ok());
    }

    #[test]
    fn guard_rejects_an_empty_source_and_a_small_total() {
        let empty = check_counts(4_000, &[("a".to_owned(), 5), ("b".to_owned(), 0)]);
        assert!(empty.is_err_and(|e| e.contains("`b`")));
        assert!(check_counts(2_999, &[("a".to_owned(), 5)]).is_err());
    }
}
