use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow};
use clap::{Parser, ValueEnum};
use ignore::WalkBuilder;
use oxyaml_ide::diagnostics::{Diagnostic, Severity};
use oxyaml_server::{BatchDiagnostics, WORKER_STACK};
use oxyaml_settings::Settings;
use rayon::prelude::*;
use url::Url;

const CONFIG_NAME: &str = ".oxyaml.toml";

#[derive(Parser)]
#[command(
    bin_name = "oxyaml check",
    about = "Validate YAML files against their schemas"
)]
struct Args {
    /// Files or directories to check.
    #[arg(value_name = "PATH", default_value = ".")]
    paths: Vec<PathBuf>,
    /// Use this settings file in place of .oxyaml.toml.
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,
    /// Diagnostic output format.
    #[arg(long, value_enum, default_value = "text")]
    format: OutputFormat,
}

#[derive(Clone, ValueEnum)]
enum OutputFormat {
    Text,
}

struct FileDiagnostics {
    path: PathBuf,
    diagnostics: Vec<Diagnostic>,
}

pub(crate) fn run(args: Vec<OsString>) -> Result<ExitCode> {
    let args = match Args::try_parse_from(std::iter::once(OsString::from("check")).chain(args)) {
        Ok(args) => args,
        Err(error) => {
            error.print()?;
            return Ok(ExitCode::from(u8::try_from(error.exit_code()).unwrap_or(2)));
        }
    };
    let cwd = std::env::current_dir().context("find the current directory")?;
    let (settings, root) = load_settings(&cwd, args.config.as_deref())?;
    let (paths, mut failures) = discover_files(&cwd, args.paths);
    let mut files = Vec::new();
    if !paths.is_empty() {
        let validator = BatchDiagnostics::new(settings, &file_uri(&root)?);
        let pool = rayon::ThreadPoolBuilder::new()
            .stack_size(WORKER_STACK)
            .build()
            .context("start check workers")?;
        let results: Vec<_> = pool.install(|| {
            paths
                .into_par_iter()
                .map(|path| check_file(path, &validator))
                .collect()
        });
        for result in results {
            match result {
                Ok(file) => files.push(file),
                Err(error) => failures.push(error),
            }
        }
    }
    let errors = files
        .iter()
        .flat_map(|file| &file.diagnostics)
        .filter(|diagnostic| diagnostic.severity == Severity::Error)
        .count();
    match args.format {
        OutputFormat::Text => write_text(io::stdout().lock(), &cwd, &files, errors)?,
    }
    for error in &failures {
        eprintln!("oxyaml: {error:#}");
    }
    Ok(ExitCode::from(u8::from(errors > 0 || !failures.is_empty())))
}

fn load_settings(cwd: &Path, config: Option<&Path>) -> Result<(Settings, PathBuf)> {
    if let Some(config) = config {
        return read_config(&cwd.join(config));
    }
    for ancestor in cwd.ancestors() {
        let config = ancestor.join(CONFIG_NAME);
        if config
            .try_exists()
            .with_context(|| format!("find {}", config.display()))?
        {
            return read_config(&config);
        }
    }
    Ok((Settings::default(), cwd.to_owned()))
}

fn read_config(path: &Path) -> Result<(Settings, PathBuf)> {
    let source = fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    let settings =
        Settings::from_toml(&source).with_context(|| format!("parse {}", path.display()))?;
    let root = path
        .parent()
        .with_context(|| format!("find directory containing {}", path.display()))?;
    Ok((settings, root.to_owned()))
}

fn discover_files(cwd: &Path, inputs: Vec<PathBuf>) -> (Vec<PathBuf>, Vec<anyhow::Error>) {
    let mut files = Vec::new();
    let mut failures = Vec::new();
    for input in inputs {
        let path: PathBuf = cwd.join(input).components().collect();
        match path.metadata() {
            Ok(metadata) if metadata.is_dir() => walk_directory(&path, &mut files, &mut failures),
            Ok(metadata) if metadata.is_file() => files.push(path),
            Ok(_) => failures.push(anyhow!("{} is not a file or directory", path.display())),
            Err(error) => {
                failures
                    .push(anyhow::Error::new(error).context(format!("read {}", path.display())));
            }
        }
    }
    files.sort_unstable();
    files.dedup();
    (files, failures)
}

fn walk_directory(path: &Path, files: &mut Vec<PathBuf>, failures: &mut Vec<anyhow::Error>) {
    for entry in WalkBuilder::new(path)
        .hidden(false)
        .require_git(false)
        .filter_entry(|entry| entry.file_name() != ".git")
        .build()
    {
        match entry {
            Ok(entry) => {
                if let Some(error) = entry.error() {
                    failures.push(anyhow!("{}: {error}", entry.path().display()));
                }
                if entry.file_type().is_some_and(|kind| kind.is_file())
                    && entry.path().extension().is_some_and(|extension| {
                        extension.eq_ignore_ascii_case("yaml")
                            || extension.eq_ignore_ascii_case("yml")
                    })
                {
                    files.push(entry.into_path());
                }
            }
            Err(error) => failures.push(error.into()),
        }
    }
}

fn file_uri(path: &Path) -> Result<Url> {
    Url::from_file_path(path).map_err(|()| anyhow!("cannot make a file URI for {}", path.display()))
}

fn check_file(path: PathBuf, validator: &BatchDiagnostics) -> Result<FileDiagnostics> {
    let text = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    let diagnostics = validator.check(&file_uri(&path)?, text);
    Ok(FileDiagnostics { path, diagnostics })
}

fn write_text(
    mut output: impl Write,
    cwd: &Path,
    files: &[FileDiagnostics],
    errors: usize,
) -> io::Result<()> {
    for file in files {
        let path = file.path.strip_prefix(cwd).unwrap_or(&file.path).display();
        for diagnostic in &file.diagnostics {
            let at = diagnostic.range.start;
            let severity = match diagnostic.severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
                Severity::Information => "information",
                Severity::Hint => "hint",
            };
            writeln!(
                output,
                "{path}:{}:{}: {severity}: {}",
                u64::from(at.line) + 1,
                u64::from(at.col) + 1,
                diagnostic.message,
            )?;
        }
    }
    let count = files.len();
    let file = if count == 1 { "file" } else { "files" };
    let error = if errors == 1 { "error" } else { "errors" };
    writeln!(output, "Checked {count} {file}, {errors} {error}")
}
