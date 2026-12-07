# Changelog

All notable changes are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## 1.2.0

### Added

- `yaml.kubernetesCRDs`: validate custom resources against your own CRD files, such as
  `kubectl get crd -o yaml` output or a chart's `crds/` folder. They take precedence over the remote
  CRD catalog and work offline.
- `oxyaml check -` checks standard input, such as `helm template` output. `--stdin-filename`
  sets the name that schema associations match.
- A directory walk skips the `templates/` folder of each Helm chart and says so, instead of
  reporting errors on templates that are not YAML until Helm renders them.

### Fixed

- Kubernetes manifests associated with the `kubernetes` schema were not validated: resolving the
  Kubernetes schema bundle exceeded an internal work limit, and the documents got no schema.

### Security

- serde_json 1.0.157, for two advisories published on 2026-12-07 (stack overflow on deeply nested
  JSON, `RawValue` from `Map`).

## 1.1.1

### Fixed

- Integer keys larger than 2^53, such as `123456789012345671` and `123456789012345672`, are no
  longer reported as duplicates.
- Flow collection keys such as `{ a: 1 }: 1` on consecutive lines, or after a blank or comment
  line, no longer report "Map comment with trailing content".
- Accepting a completion inside an empty quoted string (`key: ""`) no longer leaves a stray quote.

## 1.1.0

### Added

- `yaml.folding.regions`: fold `#region` / `#endregion` comment blocks. Off by default.
- `yaml.format.preserveQuotes`: the formatter keeps each string's quote style as written. Off by
  default.

## 1.0.1

### Added

- Published on crates.io: `cargo install --locked oxyaml` or `cargo binstall oxyaml`.
- The GitHub Action resolves the moving `v1` tag to the latest release binary, and has a
  Marketplace icon and description.

### Changed

- Releases publish to the VS Code Marketplace with trusted publishing, and update the winget
  package and the pre-commit mirror automatically.

### Fixed

- npm install command in the release notes now uses the `@marwanvx/oxyaml` package name.

## 1.0.0

### Added

- Native YAML language server with the `--stdio` command, `yaml.*` settings, and schema
  associations used by yaml-language-server.
- YAML 1.1 and 1.2 diagnostics, custom tags, style rules, and JSON Schema validation for
  SchemaStore, Kubernetes, and custom resources.
- Schema-aware completion and hover, formatting and on-type indentation, quick fixes, schema
  lenses, document symbols, folding, selection ranges, links, and anchor navigation and rename.
- `oxyaml check` for files and directories, with text, JSON, and SARIF output. Includes a
  pre-commit hook and GitHub Action.
- Release packaging for Linux, macOS, and Windows on x86-64 and ARM64, with shell and PowerShell
  installers, Homebrew and npm packages, and PyPI wheels.
- VS Code extension with a bundled binary, Zed extension, and Claude Code plugin.
- Migration instructions for those editors and for Neovim, Helix, Sublime Text, and Emacs.
