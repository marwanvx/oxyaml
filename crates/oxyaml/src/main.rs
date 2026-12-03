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
            let status = oxyaml_server::serve_stdio().context("language server failed")?;
            Ok(ExitCode::from(status.code()))
        }
    }
}
