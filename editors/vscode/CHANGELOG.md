# Changelog

All notable changes to the `oxyaml` VS Code extension are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this extension
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.2.0]

### Added

- `yaml.kubernetesCRDs`: validate custom resources against your own CRD files, such as
  `kubectl get crd -o yaml` output. They take precedence over the remote CRD catalog and work
  offline.

### Fixed

- Kubernetes manifests associated with the `kubernetes` schema were not validated: resolving the
  Kubernetes schema bundle exceeded an internal work limit, and the documents got no schema.

## [1.1.1]

### Fixed

- Integer keys larger than 2^53, such as `123456789012345671` and `123456789012345672`, are no
  longer reported as duplicates.
- Flow collection keys such as `{ a: 1 }: 1` on consecutive lines, or after a blank or comment
  line, no longer report "Map comment with trailing content".
- Accepting a completion inside an empty quoted string (`key: ""`) no longer leaves a stray quote.

## [1.1.0]

### Added

- `yaml.folding.regions`: fold `#region` / `#endregion` comment blocks. Off by default.
- `yaml.format.preserveQuotes`: the formatter keeps each string's quote style as written. Off by
  default.

## [1.0.1]

### Changed

- Bundles oxyaml 1.0.1. No extension changes.

## [1.0.0]

### Added

- Bundled native `oxyaml` Rust language server per platform (no Node.js runtime required).
- Full `yaml.*` settings parity with `redhat.vscode-yaml`, plus `oxyaml.path` and `oxyaml.trace.server`.
- YAML 1.1 and 1.2 syntax and style diagnostics, JSON Schema Store and Kubernetes CRD validation,
  schema-aware completion, hover, formatting, on-type indentation, code actions, schema CodeLens,
  document symbols, folding, selection ranges, links, and anchor navigation and rename.
- Status bar schema picker (`YAML: Select schema`) with schema version selection and modeline /
  `yaml.schemas` persistence.
- Schema contributor API and `json-schema:` document content provider for ecosystem extensions.
- `oxyaml: Check workspace` command to validate all YAML files in the workspace (including unopened
  files) via `oxyaml check --format json`.
- Automatic conflict detection for `redhat.vscode-yaml` (offers to disable it for the workspace)
  and legacy YAML extensions.
- Getting Started walkthrough covering opening a YAML file, selecting a schema, running
  `oxyaml: Check workspace`, and migrating from Red Hat YAML.
- Platform-specific VSIX packaging for `linux-x64`, `linux-arm64`, `alpine-x64`, `alpine-arm64`,
  `darwin-x64`, `darwin-arm64`, `win32-x64`, and `win32-arm64`.
