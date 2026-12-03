//! Repository automation. Run `cargo xtask help` for the list of tasks.

mod corpus;
mod done;
mod gc;
mod lint;
mod parity;

use std::process::{Command, ExitCode};

const TASKS: &[(&str, &str)] = &[
    (
        "ci",
        "lint, format check, clippy with warnings denied, tests (same as CI)",
    ),
    (
        "lint",
        "repository checks: dependency docs, DIFFERENCES tests, LSP literals, stale paths, pinned actions",
    ),
    (
        "done",
        "<task-id> -m <msg> [--next <text>] [--no-push]: verify, tick, update STATUS.md, commit on a task branch, open a PR with auto-merge",
    ),
    (
        "gc",
        "prune stale workspace build and incremental units (> 90 min) across worktrees",
    ),
    (
        "corpus",
        "fetch the pinned corpus sources into tools/corpus/data/",
    ),
    (
        "parity-baseline",
        "build oxyaml, replay parity, write tools/parity/baseline.json",
    ),
    ("help", "this list"),
];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let task = args.first().cloned().unwrap_or_else(|| "help".to_owned());
    if task == "ci" {
        return if ci_steps() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    if task == "lint" {
        return lint::run();
    }
    if task == "done" {
        return done::run(&args[1..]);
    }
    if task == "gc" {
        return gc::run();
    }
    if task == "corpus" {
        return corpus::run();
    }
    if task == "parity-baseline" {
        return parity::run();
    }
    for (name, about) in TASKS {
        println!("cargo xtask {name:<15} {about}");
    }
    ExitCode::SUCCESS
}

/// Runs lint, then the same steps as CI; true when all pass.
fn ci_steps() -> bool {
    if !lint::check() {
        return false;
    }
    let steps: &[&[&str]] = &[
        &["fmt", "--all", "--check"],
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ],
        // Without dev-dependencies, so the shipped feature set (no `test-requests`) is linted too.
        &[
            "clippy",
            "--workspace",
            "--lib",
            "--bins",
            "--locked",
            "--",
            "-D",
            "warnings",
        ],
        &["test", "--workspace", "--locked"],
    ];
    for args in steps {
        println!("$ cargo {}", args.join(" "));
        let ok = Command::new(env!("CARGO"))
            .args(*args)
            .status()
            .is_ok_and(|status| status.success());
        if !ok {
            return false;
        }
    }
    true
}
