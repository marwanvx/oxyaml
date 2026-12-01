//! `cargo xtask parity-baseline`: build oxyaml and write tools/parity/baseline.json from a replay run.

use std::path::Path;
use std::process::{Command, ExitCode};

pub fn run() -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in the workspace root");
    let built = Command::new(env!("CARGO"))
        .args(["build", "--bin", "oxyaml"])
        .current_dir(root)
        .status()
        .is_ok_and(|status| status.success());
    if !built {
        return ExitCode::FAILURE;
    }
    let binary = root.join("target/debug/oxyaml");
    let ok = Command::new("node")
        .args([
            "tools/parity/run.mjs",
            "--set",
            "all",
            "--replay",
            "--write-baseline",
            "--",
        ])
        .arg(binary)
        .arg("--stdio")
        .current_dir(root)
        .status()
        .is_ok_and(|status| status.success());
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
