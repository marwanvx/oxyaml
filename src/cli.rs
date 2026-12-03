//! Launch flags, mirroring yaml-language-server's `bin` script and vscode-languageserver's
//! `createConnection` (docs/DIFFERENCES.md entry 5).

use std::ffi::{OsStr, OsString};

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// Speak LSP on stdin/stdout (no transport flag, or `--stdio`).
    ServeStdio,
    /// `--version`: print the version and exit.
    Version,
    /// `--help`: print usage and exit.
    Help,
    /// A transport other than stdio; the payload is the flag as given, for the message.
    UnsupportedTransport(String),
    /// Validate files with `oxyaml check`.
    Check(Vec<OsString>),
}

/// Reads the arguments after the program name.
///
/// A leading `check` passes the remaining arguments to its own parser. For the server,
/// `--version`/`-version`/`-V` and `--help`/`-help`/`-h` win anywhere. Otherwise the first
/// transport flag decides, in the shapes vscode-languageserver accepts (`--socket=1` and
/// `--socket 1`); any other argument is ignored.
pub fn parse<I, S>(args: I) -> Command
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut args = args.into_iter().peekable();
    if args.next_if(|arg| arg.as_ref() == "check").is_some() {
        return Command::Check(args.map(|arg| arg.as_ref().to_owned()).collect());
    }
    let args: Vec<S> = args.collect();
    let flags = || args.iter().filter_map(|arg| arg.as_ref().to_str());
    let has = |names: &[&str]| flags().any(|arg| names.contains(&arg));
    if has(&["--version", "-version", "-V"]) {
        return Command::Version;
    }
    if has(&["--help", "-help", "-h"]) {
        return Command::Help;
    }
    for arg in flags() {
        let name = arg.split_once('=').map_or(arg, |(name, _)| name);
        match name {
            "--stdio" if arg == name => return Command::ServeStdio,
            "--node-ipc" if arg == name => return Command::UnsupportedTransport(arg.to_owned()),
            "--socket" | "--pipe" => return Command::UnsupportedTransport(arg.to_owned()),
            _ => {}
        }
    }
    Command::ServeStdio
}

/// Usage text for `--help`.
pub const HELP: &str = "Usage: oxyaml [--stdio]
       oxyaml check [PATH...]

oxyaml is a drop-in replacement for yaml-language-server.

Transport:
  --stdio            communicate using standard input/output (the default)

Other:
  check              validate YAML files (see `oxyaml check --help`)
  --version | -V     print the version and exit
  --help | -h        print this help and exit

--node-ipc, --socket and --pipe are not supported.";

/// The stderr message for an unsupported transport flag.
#[must_use]
pub fn unsupported_transport_message(flag: &str) -> String {
    format!("oxyaml: unsupported transport {flag}: only stdio is supported (run `oxyaml --stdio`)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_arguments_serve_stdio() {
        assert_eq!(parse(Vec::<&str>::new()), Command::ServeStdio);
    }

    #[test]
    fn unknown_flags_are_ignored() {
        assert_eq!(parse(["--some-flag", "x"]), Command::ServeStdio);
    }

    #[test]
    fn stdio_before_another_transport_wins_like_yls() {
        assert_eq!(parse(["--stdio", "--socket=1"]), Command::ServeStdio);
    }

    #[test]
    fn every_transport_shape_is_rejected() {
        for shape in [
            vec!["--node-ipc"],
            vec!["--socket=1"],
            vec!["--socket", "1"],
            vec!["--pipe=x"],
            vec!["--pipe", "x"],
        ] {
            assert_eq!(
                parse(&shape),
                Command::UnsupportedTransport(shape[0].to_owned()),
                "{shape:?}"
            );
        }
    }

    #[test]
    fn version_and_help_win_anywhere() {
        assert_eq!(parse(["--node-ipc", "--version"]), Command::Version);
        assert_eq!(parse(["-h"]), Command::Help);
    }

    #[test]
    fn leading_check_forwards_its_arguments_without_affecting_server_flags() {
        assert_eq!(
            parse(["check", "--help"]),
            Command::Check(vec![OsString::from("--help")])
        );
        assert_eq!(parse(["--stdio", "check"]), Command::ServeStdio);
    }
}
