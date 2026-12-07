use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, anyhow};
use clap::{Parser, ValueEnum};
use ignore::WalkBuilder;
use oxyaml_ide::diagnostics::{Diagnostic, Severity};
use oxyaml_server::{BatchDiagnostics, WORKER_STACK, diagnostic_json};
use oxyaml_settings::Settings;
use rayon::prelude::*;
use serde::Serialize;
use url::Url;

const CONFIG_NAME: &str = ".oxyaml.toml";

#[derive(Parser)]
#[command(
    bin_name = "oxyaml check",
    about = "Validate YAML files against their schemas"
)]
struct Args {
    /// Files or directories to check (defaults to the current directory); `-` reads standard input.
    #[arg(value_name = "PATH")]
    paths: Vec<PathBuf>,
    /// Use this settings file in place of .oxyaml.toml.
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,
    /// Diagnostic output format.
    #[arg(long, value_enum, default_value = "text")]
    format: OutputFormat,
    /// File name that schema associations match when a PATH is `-` (standard input).
    #[arg(long, value_name = "NAME", default_value = "stdin.yaml")]
    stdin_filename: PathBuf,
}

#[derive(Clone, ValueEnum)]
enum OutputFormat {
    Text,
    Json,
    Sarif,
}

pub(crate) struct FileDiagnostics {
    pub(crate) path: PathBuf,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

pub(crate) fn run(args: Vec<OsString>) -> Result<ExitCode> {
    let args = match Args::try_parse_from(std::iter::once(OsString::from("check")).chain(args)) {
        Ok(args) => args,
        Err(error) => {
            error.print()?;
            return Ok(ExitCode::from(u8::try_from(error.exit_code()).unwrap_or(2)));
        }
    };
    let cwd = std::env::current_dir()
        .and_then(|path| resolve_directory(&path))
        .context("find the current directory")?;
    let (settings, root) = load_settings(&cwd, args.config.as_deref())?;
    let explicit = !args.paths.is_empty();
    let (stdin, inputs): (Vec<_>, Vec<_>) = args
        .paths
        .into_iter()
        .partition(|path| path == Path::new("-"));
    let stdin = if stdin.is_empty() {
        None
    } else {
        let mut text = String::new();
        io::Read::read_to_string(&mut io::stdin().lock(), &mut text)
            .context("read standard input")?;
        Some((
            cwd.join(&args.stdin_filename)
                .components()
                .collect::<PathBuf>(),
            text,
        ))
    };
    let mut discovered = Discovered::default();
    if explicit {
        discovered.add(&cwd, inputs);
    } else {
        discovered.walk(&cwd);
    }
    let Discovered {
        files: mut paths,
        mut failures,
        helm_templates,
    } = discovered;
    paths.sort_unstable();
    paths.dedup();
    let mut files = Vec::new();
    let mut warnings = Vec::new();
    if paths.is_empty() && stdin.is_none() {
        if explicit && failures.is_empty() {
            failures.push(anyhow!("no YAML files found in the specified paths"));
        }
    } else {
        let validator = BatchDiagnostics::new(settings, &file_uri(&root)?);
        warnings.extend(validator.warnings().iter().cloned());
        if let Some((path, text)) = stdin {
            let diagnostics = validator.check(&file_uri(&path)?, text);
            files.push(FileDiagnostics { path, diagnostics });
        }
        let pool = rayon::ThreadPoolBuilder::new()
            .stack_size(WORKER_STACK)
            .build()
            .context("start check workers")?;
        let results = pool.install(|| check_paths(paths, |path| check_file(path, &validator)));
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
        OutputFormat::Json => write_json(io::stdout().lock(), &cwd, &files)?,
        OutputFormat::Sarif => crate::sarif::write_sarif(io::stdout().lock(), &root, &files)?,
    }
    if !helm_templates.is_empty() {
        let charts = helm_templates.len();
        let plural = if charts == 1 { "" } else { "s" };
        eprintln!(
            "oxyaml: skipped the templates of {charts} Helm chart{plural} ({}); check the rendered output: helm template <chart> | oxyaml check -",
            helm_templates
                .iter()
                .map(|dir| display_path(&cwd, dir))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    for warning in &warnings {
        eprintln!("oxyaml: warning: {warning}");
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
    let root = resolve_directory(root).with_context(|| format!("resolve {}", root.display()))?;
    Ok((settings, root))
}

fn resolve_directory(path: &Path) -> io::Result<PathBuf> {
    let path = path.canonicalize()?;
    #[cfg(windows)]
    // Canonicalization uses verbatim prefixes, which would leak into displayed paths.
    let path = Url::from_file_path(&path)
        .and_then(|uri| uri.to_file_path())
        .unwrap_or(path);
    Ok(path)
}

/// YAML files found under the inputs, and the Helm chart template directories a walk skipped.
#[derive(Default)]
struct Discovered {
    files: Vec<PathBuf>,
    failures: Vec<anyhow::Error>,
    helm_templates: Vec<PathBuf>,
}

impl Discovered {
    fn add(&mut self, cwd: &Path, inputs: Vec<PathBuf>) {
        for input in inputs {
            let path: PathBuf = cwd.join(input).components().collect();
            match resolve_input(&path) {
                Ok((path, true)) => self.walk(&path),
                Ok((path, false)) => self.files.push(path),
                Err(error) => self
                    .failures
                    .push(error.context(format!("read {}", path.display()))),
            }
        }
    }

    fn walk(&mut self, path: &Path) {
        let skipped = Arc::new(Mutex::new(Vec::new()));
        let skip = Arc::clone(&skipped);
        for entry in WalkBuilder::new(path)
            .hidden(false)
            .ignore(false)
            .git_global(false)
            .require_git(false)
            .filter_entry(move |entry| {
                if entry.file_name() == ".git" {
                    return false;
                }
                // Helm templates are not YAML until rendered; a named file is still checked.
                let helm = entry.depth() > 0
                    && entry.file_name() == "templates"
                    && entry.file_type().is_some_and(|kind| kind.is_dir())
                    && entry
                        .path()
                        .parent()
                        .is_some_and(|chart| chart.join("Chart.yaml").is_file());
                if helm {
                    skip.lock().unwrap().push(entry.path().to_owned());
                }
                !helm
            })
            .build()
        {
            match entry {
                Ok(entry) => {
                    if let Some(error) = entry.error() {
                        self.failures
                            .push(anyhow!("{}: {error}", entry.path().display()));
                    }
                    if entry.file_type().is_some_and(|kind| kind.is_file())
                        && entry.path().extension().is_some_and(|extension| {
                            extension.eq_ignore_ascii_case("yaml")
                                || extension.eq_ignore_ascii_case("yml")
                        })
                    {
                        self.files.push(entry.into_path());
                    }
                }
                Err(error) => self.failures.push(error.into()),
            }
        }
        self.helm_templates
            .extend(std::mem::take(&mut *skipped.lock().unwrap()));
    }
}

fn resolve_input(path: &Path) -> Result<(PathBuf, bool)> {
    let metadata = path.metadata()?;
    if metadata.is_dir() {
        return Ok((resolve_directory(path)?, true));
    }
    if metadata.is_file()
        && let (Some(parent), Some(name)) = (path.parent(), path.file_name())
    {
        // Keep an explicit file symlink's name for matching globs and resolving modelines.
        return Ok((resolve_directory(parent)?.join(name), false));
    }
    Err(anyhow!("not a file or directory"))
}

pub(crate) fn file_uri(path: &Path) -> Result<Url> {
    Url::from_file_path(path).map_err(|()| anyhow!("cannot make a file URI for {}", path.display()))
}

pub(crate) fn directory_uri(path: &Path) -> Result<Url> {
    Url::from_directory_path(path)
        .map_err(|()| anyhow!("cannot make a directory URI for {}", path.display()))
}

fn check_file(path: PathBuf, validator: &BatchDiagnostics) -> Result<FileDiagnostics> {
    let text = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    let diagnostics = validator.check(&file_uri(&path)?, text);
    Ok(FileDiagnostics { path, diagnostics })
}

fn check_paths(
    paths: Vec<PathBuf>,
    check: impl Fn(PathBuf) -> Result<FileDiagnostics> + Sync,
) -> Vec<Result<FileDiagnostics>> {
    paths
        .into_par_iter()
        // Adjacent files can trigger separate, expensive schema compilations. Keep each file
        // stealable so a worker does not have to finish a whole chunk after its peers go idle.
        .with_max_len(1)
        .map(|path| {
            let result = catch_unwind(AssertUnwindSafe(|| check(path.clone())));
            result.unwrap_or_else(|_| Err(anyhow!("check {}: validation panicked", path.display())))
        })
        .collect()
}

#[derive(Serialize)]
struct JsonFile {
    path: String,
    diagnostics: Vec<serde_json::Value>,
}

fn write_json(output: impl Write, cwd: &Path, files: &[FileDiagnostics]) -> Result<()> {
    let report: Vec<JsonFile> = files
        .iter()
        .map(|file| JsonFile {
            path: display_path(cwd, &file.path),
            diagnostics: file.diagnostics.iter().map(diagnostic_json).collect(),
        })
        .collect();
    write_pretty_json(output, &report)
}

pub(crate) fn write_pretty_json(output: impl Write, value: &impl Serialize) -> Result<()> {
    let mut writer = io::BufWriter::new(output);
    serde_json::to_writer_pretty(&mut writer, value)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    Ok(())
}

fn display_path(cwd: &Path, path: &Path) -> String {
    if let Ok(rel) = path.strip_prefix(cwd) {
        let mut out = String::new();
        for component in rel.components() {
            if !out.is_empty() {
                out.push('/');
            }
            out.push_str(&component.as_os_str().to_string_lossy());
        }
        if !out.is_empty() {
            return out;
        }
    }
    path.to_string_lossy().into_owned()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panicking_file_does_not_abort_the_batch() {
        let broken = PathBuf::from("panics.yaml");
        let valid = PathBuf::from("valid.yaml");
        let results = check_paths(vec![broken.clone(), valid.clone()], |path| {
            assert_ne!(path, broken, "simulated validation panic");
            Ok(FileDiagnostics {
                path,
                diagnostics: Vec::new(),
            })
        });
        let Err(error) = &results[0] else {
            panic!("expected a file failure");
        };
        assert!(error.to_string().contains("panics.yaml"), "{error}");
        assert_eq!(results[1].as_ref().unwrap().path, valid);
    }
}
