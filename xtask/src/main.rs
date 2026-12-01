//! Repository automation. Run `cargo xtask help` for the list of tasks.

mod corpus;
mod parity;

use std::process::{Command, ExitCode};

const TASKS: &[(&str, &str)] = &[
    (
        "ci",
        "format check, clippy with warnings denied, tests (same as CI)",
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
    let task = std::env::args().nth(1).unwrap_or_else(|| "help".to_owned());
    if task == "ci" {
        return ci();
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

fn ci() -> ExitCode {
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
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
