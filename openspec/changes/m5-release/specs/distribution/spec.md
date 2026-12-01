## Purpose
Making oxyaml installable in one step on every major platform and editor.

## ADDED Requirements

### Requirement: Binaries and installers
Each release SHALL publish binaries for these targets: Linux x86-64 and aarch64 (gnu and musl), macOS x86-64 and aarch64, Windows x86-64 and aarch64, with sha256 checksums and GitHub artifact attestations, plus shell, PowerShell, npm, Homebrew, PyPI and winget installers.

#### Scenario: npm
- **WHEN** a user runs `npx oxyaml --version`
- **THEN** the platform binary runs and prints the release version

#### Scenario: Homebrew
- **WHEN** a user runs `brew install <tap>/oxyaml`
- **THEN** `oxyaml --version` works

#### Scenario: Provenance
- **WHEN** a user runs `gh attestation verify` on a downloaded binary
- **THEN** the attestation for the release workflow is found

### Requirement: Editor integrations
The release SHALL ship a VS Code extension that bundles the platform binary and reads the same `yaml.*` settings as redhat.vscode-yaml, a Zed extension and a Claude Code plugin; docs SHALL give the one-line setup for Neovim, Helix, Sublime and Emacs.

#### Scenario: VS Code
- **WHEN** the extension is installed on a machine without Node.js
- **THEN** YAML files get oxyaml diagnostics and completion

#### Scenario: Red Hat extension also enabled
- **WHEN** the VS Code extension activates while redhat.vscode-yaml is enabled
- **THEN** it starts no server and offers to disable Red Hat's extension for the workspace

#### Scenario: Claude Code
- **WHEN** the plugin is installed in Claude Code
- **THEN** YAML files get diagnostics from `oxyaml --stdio`

#### Scenario: Neovim
- **WHEN** a user sets the yamlls command to `oxyaml --stdio`
- **THEN** the existing yamlls configuration works unchanged
