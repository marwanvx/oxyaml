//! Verify and tick an `OpenSpec` task, commit on a task branch, and open a PR with auto-merge.
//! `cargo xtask done <task-id> -m "<message>" [--next "<text>"] [--no-push]`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

pub fn run(args: &[String]) -> ExitCode {
    match execute(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

struct Options {
    task: String,
    message: String,
    next: Option<String>,
    push: bool,
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let usage =
        "usage: cargo xtask done <task-id> -m \"<message>\" [--next \"<text>\"] [--no-push]";
    let mut task = None;
    let mut message = None;
    let mut next = None;
    let mut push = true;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-m" => message = Some(iter.next().ok_or(usage)?.clone()),
            "--next" => next = Some(iter.next().ok_or(usage)?.clone()),
            "--no-push" => push = false,
            other if !other.starts_with('-') && task.is_none() => task = Some(other.to_owned()),
            _ => return Err(usage.to_owned()),
        }
    }
    Ok(Options {
        task: task.ok_or(usage)?,
        message: message.ok_or(usage)?,
        next,
        push,
    })
}

fn execute(args: &[String]) -> Result<(), String> {
    let options = parse_args(args)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in the workspace root")
        .to_path_buf();
    let changes = open_changes(&root)?;
    let (change, tasks, line) = find_task(&changes, &options.task)?;

    if !crate::ci_steps() {
        return Err("done: cargo xtask ci failed; the task is not ticked".to_owned());
    }
    parity_replay(&root)?;

    let current = git(&root, &["symbolic-ref", "HEAD"])?;
    let branch = current
        .trim_end()
        .strip_prefix("refs/heads/")
        .ok_or("done: HEAD must point to a local branch")?;
    let ticked = tick(tasks, line);
    let next = options
        .next
        .clone()
        .unwrap_or_else(|| default_next(&ticked, change));
    let status_path = root.join("STATUS.md");
    let status = fs::read_to_string(&status_path).map_err(|e| format!("STATUS.md: {e}"))?;
    let status = set_next_action(&status, &next)?;
    write_file(
        &root.join("openspec/changes").join(change).join("tasks.md"),
        &ticked,
    )?;
    write_file(&status_path, &status)?;

    let from_main = branch == "main";
    let branch = if from_main {
        let name = task_branch(change, &options.task);
        git(&root, &["switch", "-c", &name])?;
        name
    } else {
        branch.to_owned()
    };
    git(&root, &["add", "-A"])?;
    let message = commit_message(&options.message, change, &options.task);
    git(&root, &["commit", "-q", "-m", &message])?;
    println!("{}", git(&root, &["rev-parse", "--short", "HEAD"])?.trim());

    let published = if options.push {
        publish_task(&root, &branch, change, &options.task)
    } else {
        Ok(())
    };
    if from_main {
        git(&root, &["switch", "main"]).map_err(|restore| match &published {
            Ok(()) => restore,
            Err(publish) => format!("{publish}\n{restore}"),
        })?;
        if options.push && published.is_ok() {
            println!("git pull after the PR merges");
        }
    }
    published?;
    crate::gc::run_in(&root)?;
    Ok(())
}

fn task_branch(change: &str, id: &str) -> String {
    format!("task/{change}-{id}")
}

fn publish_task(root: &Path, branch: &str, change: &str, id: &str) -> Result<(), String> {
    let origin = git(root, &["remote", "get-url", "--push", "origin"])?;
    let origin = origin.trim_end();
    git(root, &["push", "-u", "origin", branch])?;

    // `--repo` also prevents gh merge from switching or pulling the local base branch.
    let gh_pr = |action, args: &[&str]| {
        command_output(
            root,
            Command::new("gh")
                .args(["pr", action, "--repo", origin])
                .args(args),
            &format!("gh pr {action}"),
        )
    };
    let find_pr = || {
        let fields = "url,isCrossRepository,autoMergeRequest";
        let filter =
            ".[] | select(.isCrossRepository | not) | [.url, (.autoMergeRequest != null)] | @tsv";
        let output = gh_pr(
            "list",
            &[
                "--base", "main", "--head", branch, "--json", fields, "--jq", filter,
            ],
        )?;
        parse_open_pr(&output)
    };
    let (url, auto_merge) = if let Some(pr) = find_pr()? {
        pr
    } else {
        let subject = git(root, &["log", "-1", "--format=%s"])?;
        let subject = subject.trim_end();
        let body = format!("OpenSpec change {change}, task {id}.");
        match gh_pr(
            "create",
            &[
                "--base", "main", "--head", branch, "--title", subject, "--body", &body,
            ],
        ) {
            Ok(url) => (url.trim().to_owned(), false),
            // A concurrent run may have opened the PR after the first lookup.
            Err(create) => find_pr().ok().flatten().ok_or(create)?,
        }
    };
    println!("{url}");
    if auto_merge {
        return Ok(());
    }

    let settings = command_output(
        root,
        Command::new("gh").args(["repo", "view", origin]).args([
            "--json",
            "squashMergeAllowed,mergeCommitAllowed",
            "--jq",
            "[.squashMergeAllowed, .mergeCommitAllowed] | @tsv",
        ]),
        "gh repo view",
    )?;
    let method = merge_method(&settings)?;
    gh_pr("merge", &[&url, "--auto", method, "--delete-branch"])?;
    Ok(())
}

fn parse_open_pr(output: &str) -> Result<Option<(String, bool)>, String> {
    let output = output.trim();
    if output.is_empty() {
        return Ok(None);
    }
    match output.split_once('\t') {
        Some((url, "false")) => Ok(Some((url.to_owned(), false))),
        Some((url, "true")) => Ok(Some((url.to_owned(), true))),
        _ => Err("done: unexpected output from gh pr list".into()),
    }
}

fn merge_method(output: &str) -> Result<&'static str, String> {
    match output.trim() {
        "true\ttrue" | "true\tfalse" => Ok("--squash"),
        "false\ttrue" => Ok("--merge"),
        "false\tfalse" => Err("done: GitHub allows neither squash merges nor merge commits".into()),
        _ => Err("done: unexpected merge settings from gh repo view".into()),
    }
}

fn write_file(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    command_output(
        root,
        Command::new("git").args(args),
        &format!("git {}", args.join(" ")),
    )
}

fn command_output(root: &Path, command: &mut Command, action: &str) -> Result<String, String> {
    let output = command
        .current_dir(root)
        .output()
        .map_err(|e| format!("{action}: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!(
            "{action} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// Builds oxyaml and replays the recorded oracle output; skipped when node is missing.
fn parity_replay(root: &Path) -> Result<(), String> {
    let run = |program: &str, args: &[&str]| -> Result<(), String> {
        println!("$ {program} {}", args.join(" "));
        let ok = Command::new(program)
            .args(args)
            .current_dir(root)
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            Ok(())
        } else {
            Err(format!("done: `{program} {}` failed", args.join(" ")))
        }
    };
    if Command::new("node").arg("--version").output().is_err() {
        println!("done: node not on PATH, parity replay skipped");
        return Ok(());
    }
    run(env!("CARGO"), &["build", "--locked", "-q"])?;
    run(
        "node",
        &[
            "tools/parity/run.mjs",
            "--set",
            "all",
            "--replay",
            "--check",
            "--",
            "target/debug/oxyaml",
            "--stdio",
        ],
    )
}

/// (change name, tasks.md text) for every non-archived change.
fn open_changes(root: &Path) -> Result<Vec<(String, String)>, String> {
    let dir: PathBuf = root.join("openspec/changes");
    let mut out = Vec::new();
    for entry in fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "archive" {
            continue;
        }
        if let Ok(text) = fs::read_to_string(entry.path().join("tasks.md")) {
            out.push((name, text));
        }
    }
    out.sort();
    Ok(out)
}

/// The task in the active change: the first open change (milestone order, as names sort) that still has an
/// unchecked task. Task ids repeat across changes (every tasks.md starts at 1.1), and milestones are worked in order,
/// so only the active change is searched. Returns (change, its tasks.md, line index of "- [ ] <id> ").
fn find_task<'a>(
    changes: &'a [(String, String)],
    id: &str,
) -> Result<(&'a str, &'a str, usize), String> {
    let Some((change, text)) = changes
        .iter()
        .find(|(_, text)| text.lines().any(|l| l.starts_with("- [ ] ")))
    else {
        return Err("done: no open change has an unchecked task".to_owned());
    };
    let prefix = format!("- [ ] {id} ");
    text.lines()
        .position(|l| l.starts_with(&prefix))
        .map(|line| (change.as_str(), text.as_str(), line))
        .ok_or_else(|| {
            format!("done: the active change {change} has no unchecked task \"- [ ] {id} \"")
        })
}

fn tick(text: &str, line: usize) -> String {
    text.split_inclusive('\n')
        .enumerate()
        .map(|(i, l)| {
            if i == line {
                l.replacen("- [ ]", "- [x]", 1)
            } else {
                l.to_owned()
            }
        })
        .collect()
}

fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// "<id> <text>" of the first unchecked task, cut at 120 characters.
fn default_next(tasks: &str, change: &str) -> String {
    match tasks.lines().find_map(|l| l.strip_prefix("- [ ] ")) {
        Some(task) => cut(task, 120),
        None => format!("all tasks of {change} are done; archive it"),
    }
}

/// Keeps everything up to "Next action:" on the "Current milestone:" line and replaces the rest.
fn set_next_action(status: &str, next: &str) -> Result<String, String> {
    const KEY: &str = "Next action:";
    let mut found = false;
    let lines: Vec<String> = status
        .split('\n')
        .map(|line| {
            match line
                .strip_prefix("Current milestone:")
                .and_then(|_| line.find(KEY))
            {
                Some(at) if !found => {
                    found = true;
                    format!("{}{KEY} {next}", &line[..at])
                }
                _ => line.to_owned(),
            }
        })
        .collect();
    if found {
        Ok(lines.join("\n"))
    } else {
        Err("STATUS.md: no line starting \"Current milestone:\" with \"Next action:\"".to_owned())
    }
}

/// "<message> (<m0> <id>)" where m0 is the change name up to its first dash.
fn commit_message(message: &str, change: &str, id: &str) -> String {
    let short = change.split('-').next().unwrap_or(change);
    format!("{message} ({short} {id})")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes() -> Vec<(String, String)> {
        vec![
            (
                "m1-syntax".to_owned(),
                "# T\n- [x] 1.1 a\n- [ ] 1.2 b\n- [ ] 1.3 c\n".to_owned(),
            ),
            (
                "m2-schemas".to_owned(),
                "- [ ] 1.2 dup\n- [ ] 2.1 z\n".to_owned(),
            ),
        ]
    }

    #[test]
    fn find_task_searches_only_the_active_change() {
        let all = changes();
        assert_eq!(
            find_task(&all, "1.3").unwrap(),
            ("m1-syntax", all[0].1.as_str(), 3)
        );
        // 1.2 is also unchecked in m2, but m1 is the active change.
        assert_eq!(
            find_task(&all, "1.2").unwrap(),
            ("m1-syntax", all[0].1.as_str(), 2)
        );
        assert!(
            find_task(&all, "1.1")
                .unwrap_err()
                .contains("active change m1-syntax")
        );
        assert!(find_task(&all, "2.1").is_err());
        assert!(find_task(&all, "1.").is_err());
        let finished = vec![
            ("m1".to_owned(), "- [x] 1.1 a\n".to_owned()),
            all[1].clone(),
        ];
        assert_eq!(find_task(&finished, "2.1").unwrap().0, "m2-schemas");
    }

    #[test]
    fn tick_and_default_next_follow_the_task_list() {
        let ticked = tick(&changes()[0].1, 2);
        assert_eq!(ticked, "# T\n- [x] 1.1 a\n- [x] 1.2 b\n- [ ] 1.3 c\n");
        assert_eq!(default_next(&ticked, "m1"), "1.3 c");
        assert_eq!(
            default_next("- [x] 1.1 a\n", "m1"),
            "all tasks of m1 are done; archive it"
        );
        assert_eq!(
            default_next(&format!("- [ ] 9 {}", "x".repeat(200)), "m")
                .chars()
                .count(),
            120
        );
    }

    #[test]
    fn status_next_action_is_replaced_and_milestone_kept() {
        let status =
            "# Status\n\nCurrent milestone: **M1 open**. Next action: old text\n\n## Rest\n";
        let out = set_next_action(status, "1.3 c").unwrap();
        assert_eq!(
            out,
            "# Status\n\nCurrent milestone: **M1 open**. Next action: 1.3 c\n\n## Rest\n"
        );
        assert!(set_next_action("nothing\n", "x").is_err());
    }

    #[test]
    fn commit_message_names_the_short_change_and_task() {
        assert_eq!(
            commit_message("feat: tree", "m1-syntax-and-structure", "1.1"),
            "feat: tree (m1 1.1)"
        );
    }

    #[test]
    fn arguments_require_a_task_and_a_message() {
        let a = |s: &[&str]| s.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        let defaults = parse_args(&a(&["1.1", "-m", "feat: task"])).unwrap();
        assert!(defaults.push);
        assert_eq!(defaults.message, "feat: task");
        assert_eq!(defaults.next, None);
        let ok = parse_args(&a(&["1.1", "-m", "msg", "--no-push", "--next", "n"])).unwrap();
        assert!(!ok.push && ok.next.as_deref() == Some("n") && ok.task == "1.1");
        assert!(parse_args(&a(&["1.1"])).is_err());
        assert!(parse_args(&a(&["-m", "x"])).is_err());
        assert!(parse_args(&a(&["1.1", "-m", "x", "--next"])).is_err());
    }

    #[test]
    fn task_branch_keeps_the_change_name_and_task_id() {
        assert_eq!(task_branch("m5-release", "1.1"), "task/m5-release-1.1");
    }

    #[test]
    fn merge_method_prefers_squash_and_falls_back_to_merge() {
        assert_eq!(merge_method("true\ttrue\n").unwrap(), "--squash");
        assert_eq!(merge_method("true\tfalse\n").unwrap(), "--squash");
        assert_eq!(merge_method("false\ttrue\r\n").unwrap(), "--merge");
        assert!(merge_method("false\tfalse\n").is_err());
        assert!(merge_method("false\n").is_err());
    }

    #[test]
    fn open_pr_output_reports_the_url_and_auto_merge_state() {
        let url = "https://github.com/owner/repo/pull/17";
        assert_eq!(parse_open_pr("\n").unwrap(), None);
        assert_eq!(
            parse_open_pr(&format!("{url}\tfalse\r\n")).unwrap(),
            Some((url.to_owned(), false))
        );
        assert_eq!(
            parse_open_pr(&format!("{url}\ttrue\n")).unwrap(),
            Some((url.to_owned(), true))
        );
        assert!(parse_open_pr("unexpected output\n").is_err());
    }
}
