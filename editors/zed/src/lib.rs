use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Write};
use std::path::Path;

use serde_json::{Map, Value};
use tar::Archive;
use zed_extension_api::settings::{LanguageSettings, LspSettings};
use zed_extension_api::{
    self as zed, Architecture, DownloadedFileType, GithubReleaseOptions, LanguageServerId,
    LanguageServerInstallationStatus, Os, Result, Worktree,
};

const GITHUB_REPO: &str = "marwanvx/oxyaml";
const BINARY_STEM: &str = "oxyaml";
const VERSION_DIR_PREFIX: &str = "oxyaml-";
const USE_SYSTEM_BINARY: &str = "use_system_binary";

struct OxyamlExtension {
    cached_binary_path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArchiveFormat {
    TarXz,
    Zip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ReleaseTarget {
    target_triple: &'static str,
    fallback_triple: Option<&'static str>,
    archive_format: ArchiveFormat,
    binary_name: &'static str,
}

impl ReleaseTarget {
    fn from_platform(os: Os, arch: Architecture) -> Result<Self> {
        let (target_triple, fallback_triple) = match (os, arch) {
            (Os::Mac, Architecture::Aarch64) => ("aarch64-apple-darwin", None),
            (Os::Mac, Architecture::X8664) => ("x86_64-apple-darwin", None),
            (Os::Linux, Architecture::Aarch64) => (
                "aarch64-unknown-linux-musl",
                Some("aarch64-unknown-linux-gnu"),
            ),
            (Os::Linux, Architecture::X8664) => (
                "x86_64-unknown-linux-musl",
                Some("x86_64-unknown-linux-gnu"),
            ),
            (Os::Windows, Architecture::Aarch64) => ("aarch64-pc-windows-msvc", None),
            (Os::Windows, Architecture::X8664) => ("x86_64-pc-windows-msvc", None),
            (_, Architecture::X86) => return Err("unsupported architecture: x86".to_owned()),
        };

        let (archive_format, binary_name) = match os {
            Os::Mac | Os::Linux => (ArchiveFormat::TarXz, "oxyaml"),
            Os::Windows => (ArchiveFormat::Zip, "oxyaml.exe"),
        };

        Ok(Self {
            target_triple,
            fallback_triple,
            archive_format,
            binary_name,
        })
    }

    fn asset_name(&self, triple: &str) -> String {
        let ext = match self.archive_format {
            ArchiveFormat::TarXz => "tar.xz",
            ArchiveFormat::Zip => "zip",
        };
        format!("{BINARY_STEM}-{triple}.{ext}")
    }

    fn candidate_asset_names(&self) -> Vec<String> {
        let mut names = vec![self.asset_name(self.target_triple)];
        if let Some(fallback) = self.fallback_triple {
            names.push(self.asset_name(fallback));
        }
        names
    }
}

impl OxyamlExtension {
    fn release_binary(&mut self, language_server_id: &LanguageServerId) -> Result<String> {
        if let Some(path) = &self.cached_binary_path
            && is_release_binary(path)
        {
            return Ok(path.clone());
        }

        let (os, arch) = zed::current_platform();
        let target = ReleaseTarget::from_platform(os, arch)?;

        zed::set_language_server_installation_status(
            language_server_id,
            &LanguageServerInstallationStatus::CheckingForUpdate,
        );

        let install = Self::install_latest_release(language_server_id, &target);
        let binary_path = match install {
            Ok(path) => path,
            Err(err) => {
                let Some(path) = find_existing_binary(target.binary_name) else {
                    return Err(err);
                };
                eprintln!("oxyaml update failed, using {path}: {err}");
                path
            }
        };
        self.cached_binary_path = Some(binary_path.clone());
        Ok(binary_path)
    }

    fn install_latest_release(
        language_server_id: &LanguageServerId,
        target: &ReleaseTarget,
    ) -> Result<String> {
        let release = zed::latest_github_release(
            GITHUB_REPO,
            GithubReleaseOptions {
                require_assets: true,
                pre_release: false,
            },
        )
        .map_err(|err| format!("could not find an oxyaml release: {err}"))?;

        validate_version_segment(&release.version)?;

        let version_dir = format!("{VERSION_DIR_PREFIX}{}", release.version);
        let binary_path = format!("{version_dir}/{}", target.binary_name);
        if is_release_binary(&binary_path) {
            remove_outdated_versions(&version_dir);
            return Ok(binary_path);
        }

        let candidate_names = target.candidate_asset_names();
        let asset = candidate_names
            .iter()
            .find_map(|name| release.assets.iter().find(|asset| &asset.name == name))
            .ok_or_else(|| format!("no release asset found matching {candidate_names:?}"))?;

        zed::set_language_server_installation_status(
            language_server_id,
            &LanguageServerInstallationStatus::Downloading,
        );

        // Only completed, executable installations belong in the cache.
        let staging_dir = format!("{version_dir}/download");
        match fs::remove_dir_all(&staging_dir) {
            Ok(()) => (),
            Err(err) if err.kind() == io::ErrorKind::NotFound => (),
            Err(err) => return Err(format!("failed to clear {staging_dir}: {err}")),
        }
        fs::create_dir_all(&staging_dir)
            .map_err(|err| format!("failed to create directory {staging_dir}: {err}"))?;
        let install = install_release_asset(
            &asset.download_url,
            &asset.name,
            target.archive_format,
            &staging_dir,
            target.binary_name,
            &binary_path,
        );
        let _ = fs::remove_dir_all(&staging_dir);
        install?;
        remove_outdated_versions(&version_dir);
        Ok(binary_path)
    }
}

fn install_release_asset(
    download_url: &str,
    asset_name: &str,
    archive_format: ArchiveFormat,
    staging_dir: &str,
    binary_name: &str,
    binary_path: &str,
) -> Result<()> {
    let staged_binary = format!("{staging_dir}/{binary_name}");
    let executable = match archive_format {
        ArchiveFormat::Zip => {
            zed::download_file(download_url, staging_dir, DownloadedFileType::Zip)
                .map_err(|err| format!("failed to download {asset_name}: {err}"))?;

            if is_release_binary(&staged_binary) {
                staged_binary
            } else {
                let stem = asset_name.strip_suffix(".zip").unwrap_or(asset_name);
                format!("{staging_dir}/{stem}/{binary_name}")
            }
        }
        ArchiveFormat::TarXz => {
            let archive_path = format!("{staging_dir}/{asset_name}");
            zed::download_file(
                download_url,
                &archive_path,
                DownloadedFileType::Uncompressed,
            )
            .map_err(|err| format!("failed to download {asset_name}: {err}"))?;

            let tar_path = format!("{archive_path}.tar");
            extract_tar_xz_binary(
                Path::new(&archive_path),
                Path::new(&tar_path),
                Path::new(&staged_binary),
                binary_name,
            )?;
            staged_binary
        }
    };

    if !is_release_binary(&executable) {
        return Err(format!(
            "{asset_name} did not contain a usable {binary_name} (invalid size or missing file)"
        ));
    }
    if archive_format == ArchiveFormat::TarXz {
        zed::make_file_executable(&executable)
            .map_err(|err| format!("failed to make {executable} executable: {err}"))?;
    }
    fs::rename(&executable, binary_path)
        .map_err(|err| format!("failed to move {executable} to {binary_path}: {err}"))
}

fn extract_tar_xz_binary(
    archive_path: &Path,
    tar_path: &Path,
    dest_path: &Path,
    binary_name: &str,
) -> Result<()> {
    {
        let xz_file = File::open(archive_path)
            .map_err(|err| format!("failed to open {}: {err}", archive_path.display()))?;
        let tar_file = File::create(tar_path)
            .map_err(|err| format!("failed to create {}: {err}", tar_path.display()))?;
        let mut reader = BufReader::new(xz_file);
        let mut writer = BufWriter::new(tar_file);
        lzma_rs::xz_decompress(&mut reader, &mut writer)
            .map_err(|err| format!("failed to decompress {}: {err}", archive_path.display()))?;
        writer
            .flush()
            .map_err(|err| format!("failed to write {}: {err}", tar_path.display()))?;
    }

    let tar_file = File::open(tar_path)
        .map_err(|err| format!("failed to open {}: {err}", tar_path.display()))?;
    let mut archive = Archive::new(BufReader::new(tar_file));
    let entries = archive
        .entries()
        .map_err(|err| format!("failed to read tar entries: {err}"))?;

    let expected_name = OsStr::new(binary_name);
    for entry in entries {
        let mut entry = entry.map_err(|err| format!("invalid tar entry: {err}"))?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let path = entry
            .path()
            .map_err(|err| format!("invalid tar entry path: {err}"))?;
        if path.file_name() == Some(expected_name) {
            let mut out = File::create(dest_path)
                .map_err(|err| format!("failed to create {}: {err}", dest_path.display()))?;
            io::copy(&mut entry, &mut out)
                .map_err(|err| format!("failed to extract {binary_name}: {err}"))?;
            return Ok(());
        }
    }

    Err(format!("archive did not contain {binary_name}"))
}

fn validate_version_segment(version: &str) -> Result<()> {
    if version.is_empty()
        || version.contains("..")
        || !version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'+'))
    {
        return Err(format!("invalid release version: {version:?}"));
    }
    Ok(())
}

fn is_release_binary(path: impl AsRef<Path>) -> bool {
    // Release binaries are several MiB on each target.
    fs::symlink_metadata(path)
        .is_ok_and(|stat| stat.is_file() && (64 * 1024..=128 * 1024 * 1024).contains(&stat.len()))
}

fn find_existing_binary(binary_name: &str) -> Option<String> {
    fs::read_dir(".").ok()?.flatten().find_map(|entry| {
        let dir_name = entry.file_name();
        let dir_str = dir_name.to_str()?;
        if !dir_str.starts_with(VERSION_DIR_PREFIX) {
            return None;
        }
        let candidate = entry.path().join(binary_name);
        is_release_binary(&candidate).then(|| candidate.to_string_lossy().into_owned())
    })
}

fn remove_outdated_versions(current_version_dir: &str) {
    let Ok(entries) = fs::read_dir(".") else {
        return;
    };
    for entry in entries.flatten() {
        if entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(VERSION_DIR_PREFIX) && name != current_version_dir)
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Builds the LSP `workspace/configuration` payload matching Zed's built-in `yaml-language-server`
/// setup: `[yaml].editor.tabSize`, `yaml.format.enable = true`, and user `lsp.oxyaml.settings`.
fn build_workspace_configuration(tab_size: Option<u32>, user_settings: Option<Value>) -> Value {
    let mut root = Map::new();
    let mut yaml_defaults = Map::new();
    yaml_defaults.insert("format".to_owned(), serde_json::json!({ "enable": true }));
    root.insert("yaml".to_owned(), Value::Object(yaml_defaults));

    if let Some(tab_size) = tab_size {
        root.insert(
            "[yaml]".to_owned(),
            serde_json::json!({ "editor.tabSize": tab_size }),
        );
    }

    let mut config = Value::Object(root);
    if let Some(Value::Object(mut settings_map)) = user_settings {
        const SECTION_KEYS: [&str; 4] = ["yaml", "http", "[yaml]", "editor"];
        settings_map.shift_remove(USE_SYSTEM_BINARY);
        let has_section_key = SECTION_KEYS
            .iter()
            .any(|key| settings_map.contains_key(*key));

        if has_section_key {
            merge_json(&mut config, Value::Object(settings_map));
        } else {
            merge_json(&mut config["yaml"], Value::Object(settings_map));
        }
    }

    config
}

fn merge_json(target: &mut Value, source: Value) {
    match (target, source) {
        (Value::Object(target_map), Value::Object(source_map)) => {
            for (key, value) in source_map {
                match target_map.get_mut(&key) {
                    Some(existing) => merge_json(existing, value),
                    None => {
                        target_map.insert(key, value);
                    }
                }
            }
        }
        (target_slot, source_value) => {
            *target_slot = source_value;
        }
    }
}

fn expand_home_schemas(config: &mut Value, home: &str) {
    let Some(schemas) = config
        .get_mut("yaml")
        .and_then(|yaml| yaml.get_mut("schemas"))
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    let home = home.trim_end_matches(['/', '\\']);
    *schemas = std::mem::take(schemas)
        .into_iter()
        .map(|(uri, patterns)| {
            let relative = uri.strip_prefix("~/").or_else(|| uri.strip_prefix("~\\"));
            let uri = match relative {
                Some(relative) => format!("{home}/{relative}"),
                None => uri,
            };
            (uri, patterns)
        })
        .collect();
}

impl zed::Extension for OxyamlExtension {
    fn new() -> Self {
        Self {
            cached_binary_path: None,
        }
    }

    fn language_server_command(
        &mut self,
        language_server_id: &LanguageServerId,
        worktree: &Worktree,
    ) -> Result<zed::Command> {
        let use_system_binary = LspSettings::for_worktree(language_server_id.as_ref(), worktree)
            .ok()
            .and_then(|lsp| lsp.settings)
            .and_then(|settings| settings.get(USE_SYSTEM_BINARY)?.as_bool())
            .unwrap_or_default();
        let command = use_system_binary
            .then(|| worktree.which(BINARY_STEM))
            .flatten()
            .map_or_else(|| self.release_binary(language_server_id), Ok);
        let status = match &command {
            Ok(_) => LanguageServerInstallationStatus::None,
            Err(err) => LanguageServerInstallationStatus::Failed(err.clone()),
        };
        zed::set_language_server_installation_status(language_server_id, &status);
        Ok(zed::Command {
            command: command?,
            args: vec!["--stdio".to_owned()],
            env: worktree.shell_env(),
        })
    }

    fn language_server_initialization_options(
        &mut self,
        language_server_id: &LanguageServerId,
        worktree: &Worktree,
    ) -> Result<Option<Value>> {
        let options = LspSettings::for_worktree(language_server_id.as_ref(), worktree)
            .ok()
            .and_then(|lsp_settings| lsp_settings.initialization_options);
        Ok(options)
    }

    fn language_server_workspace_configuration(
        &mut self,
        language_server_id: &LanguageServerId,
        worktree: &Worktree,
    ) -> Result<Option<Value>> {
        let tab_size = LanguageSettings::for_worktree(Some("YAML"), worktree)
            .ok()
            .map(|settings| settings.tab_size.get());
        let user_settings = LspSettings::for_worktree(language_server_id.as_ref(), worktree)
            .ok()
            .and_then(|lsp_settings| lsp_settings.settings);

        let mut config = build_workspace_configuration(tab_size, user_settings);
        let home_var = match zed::current_platform().0 {
            Os::Windows => "USERPROFILE",
            Os::Linux | Os::Mac => "HOME",
        };
        if let Some((_, home)) = worktree
            .shell_env()
            .into_iter()
            .find(|(key, value)| key.eq_ignore_ascii_case(home_var) && !value.is_empty())
        {
            expand_home_schemas(&mut config, &home);
        }
        Ok(Some(config))
    }
}

zed::register_extension!(OxyamlExtension);

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn platform_mapping_matches_cargo_dist_targets() {
        let cases = [
            (
                Os::Mac,
                Architecture::Aarch64,
                "aarch64-apple-darwin",
                vec!["oxyaml-aarch64-apple-darwin.tar.xz"],
                ArchiveFormat::TarXz,
                "oxyaml",
            ),
            (
                Os::Mac,
                Architecture::X8664,
                "x86_64-apple-darwin",
                vec!["oxyaml-x86_64-apple-darwin.tar.xz"],
                ArchiveFormat::TarXz,
                "oxyaml",
            ),
            (
                Os::Linux,
                Architecture::Aarch64,
                "aarch64-unknown-linux-musl",
                vec![
                    "oxyaml-aarch64-unknown-linux-musl.tar.xz",
                    "oxyaml-aarch64-unknown-linux-gnu.tar.xz",
                ],
                ArchiveFormat::TarXz,
                "oxyaml",
            ),
            (
                Os::Linux,
                Architecture::X8664,
                "x86_64-unknown-linux-musl",
                vec![
                    "oxyaml-x86_64-unknown-linux-musl.tar.xz",
                    "oxyaml-x86_64-unknown-linux-gnu.tar.xz",
                ],
                ArchiveFormat::TarXz,
                "oxyaml",
            ),
            (
                Os::Windows,
                Architecture::Aarch64,
                "aarch64-pc-windows-msvc",
                vec!["oxyaml-aarch64-pc-windows-msvc.zip"],
                ArchiveFormat::Zip,
                "oxyaml.exe",
            ),
            (
                Os::Windows,
                Architecture::X8664,
                "x86_64-pc-windows-msvc",
                vec!["oxyaml-x86_64-pc-windows-msvc.zip"],
                ArchiveFormat::Zip,
                "oxyaml.exe",
            ),
        ];

        for (os, arch, expected_triple, expected_assets, expected_fmt, expected_bin) in cases {
            let target = ReleaseTarget::from_platform(os, arch).expect("supported target");
            assert_eq!(target.target_triple, expected_triple);
            assert_eq!(target.candidate_asset_names(), expected_assets);
            assert_eq!(target.archive_format, expected_fmt);
            assert_eq!(target.binary_name, expected_bin);
        }

        assert!(ReleaseTarget::from_platform(Os::Linux, Architecture::X86).is_err());
        assert!(ReleaseTarget::from_platform(Os::Windows, Architecture::X86).is_err());
    }

    #[test]
    fn release_version_rejects_path_traversal() {
        assert!(validate_version_segment("v1.0.0").is_ok());
        assert!(validate_version_segment("").is_err());
        assert!(validate_version_segment("../evil").is_err());
        assert!(validate_version_segment("v1.0/sub").is_err());
        assert!(validate_version_segment("v1.0\\sub").is_err());
    }

    #[test]
    fn extract_tar_xz_finds_nested_cargo_dist_binary() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let temp_dir = std::env::temp_dir().join(format!("oxyaml-zed-test-{nanos}"));
        fs::create_dir_all(&temp_dir).expect("create temp dir");

        let payload = b"#!/bin/sh\necho oxyaml\n";
        let mut tar_bytes = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut tar_bytes);
            let mut header = tar::Header::new_gnu();
            header.set_size(payload.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(
                    &mut header,
                    "oxyaml-x86_64-unknown-linux-gnu/oxyaml",
                    &payload[..],
                )
                .expect("append tar entry");
            builder.finish().expect("finish tar");
        }

        let archive_path = temp_dir.join("oxyaml-x86_64-unknown-linux-gnu.tar.xz");
        let tar_path = temp_dir.join("oxyaml.tar");
        let dest_path = temp_dir.join("oxyaml");
        {
            let mut xz_out = File::create(&archive_path).expect("create xz");
            lzma_rs::xz_compress(&mut BufReader::new(&tar_bytes[..]), &mut xz_out)
                .expect("compress xz");
            xz_out.flush().expect("flush xz");
        }

        extract_tar_xz_binary(&archive_path, &tar_path, &dest_path, "oxyaml")
            .expect("extract binary");
        let extracted = fs::read(&dest_path).expect("read extracted binary");
        assert_eq!(extracted, payload);
        assert!(!is_release_binary(&dest_path), "reject a truncated binary");
        File::options()
            .write(true)
            .open(&dest_path)
            .expect("open dummy binary")
            .set_len(4 * 1024 * 1024)
            .expect("size the dummy binary");
        assert!(is_release_binary(&dest_path));

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn workspace_configuration_matches_zed_yaml_setup() {
        let default_cfg = build_workspace_configuration(Some(2), None);
        assert_eq!(
            default_cfg,
            serde_json::json!({
                "[yaml]": { "editor.tabSize": 2 },
                "yaml": { "format": { "enable": true } }
            })
        );

        let nested_cfg = build_workspace_configuration(
            Some(4),
            Some(serde_json::json!({
                "use_system_binary": true,
                "yaml": {
                    "keyOrdering": true,
                    "format": { "singleQuote": true },
                    "schemas": { "https://example.com/schema.json": "*.yaml" }
                },
                "http": { "proxyStrictSSL": false }
            })),
        );
        assert_eq!(
            nested_cfg,
            serde_json::json!({
                "[yaml]": { "editor.tabSize": 4 },
                "yaml": {
                    "keyOrdering": true,
                    "format": { "enable": true, "singleQuote": true },
                    "schemas": { "https://example.com/schema.json": "*.yaml" }
                },
                "http": { "proxyStrictSSL": false }
            })
        );

        let flat_cfg = build_workspace_configuration(
            Some(2),
            Some(serde_json::json!({
                "use_system_binary": false,
                "validate": false,
                "hover": true
            })),
        );
        assert_eq!(
            flat_cfg,
            serde_json::json!({
                "[yaml]": { "editor.tabSize": 2 },
                "yaml": {
                    "format": { "enable": true },
                    "validate": false,
                    "hover": true
                }
            })
        );
    }

    #[test]
    fn home_schema_paths_expand_in_configuration_order() {
        let mut config = serde_json::json!({
            "yaml": {
                "schemas": {
                    "~/schemas/z.json": "*.yaml",
                    "./schemas/local.json": "local.yaml",
                    "https://example.com/schema.json": "remote.yaml"
                }
            }
        });
        expand_home_schemas(&mut config, "/home/editor");
        let schemas = config["yaml"]["schemas"]
            .as_object()
            .expect("schema mappings");
        assert_eq!(
            schemas.keys().map(String::as_str).collect::<Vec<_>>(),
            [
                "/home/editor/schemas/z.json",
                "./schemas/local.json",
                "https://example.com/schema.json",
            ]
        );
    }
}
