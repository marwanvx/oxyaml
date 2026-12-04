# Changelog

All notable changes are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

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
