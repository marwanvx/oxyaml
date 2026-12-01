## Purpose
Making oxyaml installable in one step on every major platform and editor.

## ADDED Requirements

### Requirement: Binaries and installers
Each release SHALL publish signed checksums and binaries for Linux (x86-64, arm64; gnu and musl), macOS (x86-64, arm64) and Windows (x86-64, arm64), plus shell, PowerShell, npm, Homebrew and PyPI installers.

#### Scenario: npm
- **WHEN** a user runs `npx oxyaml --version`
- **THEN** the platform binary runs and prints the release version

#### Scenario: Homebrew
- **WHEN** a user runs `brew install <tap>/oxyaml`
- **THEN** `oxyaml --version` works

### Requirement: Editor integrations
The release SHALL ship a VS Code extension that bundles the platform binary and reads the same `yaml.*` settings as redhat.vscode-yaml, and a Zed extension; docs SHALL give the one-line setup for Neovim, Helix, Sublime and Emacs.

#### Scenario: VS Code
- **WHEN** the extension is installed on a machine without Node.js tools
- **THEN** YAML files get oxyaml diagnostics and completion

#### Scenario: Neovim
- **WHEN** a user sets the yamlls command to `oxyaml --stdio`
- **THEN** the existing yamlls configuration works unchanged

