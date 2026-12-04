//! `oxyaml` binary. `oxyaml` (or `oxyaml --stdio`) runs the language server;
//! `oxyaml check` validates files from the command line (milestone M4).

mod check;
mod cli;
mod sarif;

use std::process::ExitCode;

use anyhow::Context;

fn main() -> anyhow::Result<ExitCode> {
    match cli::parse(std::env::args_os().skip(1)) {
        cli::Command::Check(args) => check::run(args),
        cli::Command::Version => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        cli::Command::Help => {
            println!("{}", cli::HELP);
            Ok(ExitCode::SUCCESS)
        }
        cli::Command::UnsupportedTransport(flag) => {
            eprintln!("{}", cli::unsupported_transport_message(&flag));
            Ok(ExitCode::from(2))
        }
        cli::Command::ServeStdio => {
            #[cfg(all(target_os = "linux", target_env = "gnu"))]
            cap_glibc_arenas();
            let status = oxyaml_server::serve_stdio().context("language server failed")?;
            Ok(ExitCode::from(status.code()))
        }
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[allow(unsafe_code)]
fn cap_glibc_arenas() {
    // Cap glibc at one arena per validation worker (4): unlimited arenas keep freed parse buffers
    // per thread (5x peak RSS on big files), one arena serializes the parallel open.
    // SAFETY: called single-threaded before any worker threads exist; `M_ARENA_MAX` takes a plain integer.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 4);
    }
}
