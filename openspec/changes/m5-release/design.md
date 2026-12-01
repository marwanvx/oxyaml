> Draft — re-plan at milestone start against the archived specs and the M0 parser decision.

# Design

## Context
See proposal.md. Patterns to copy: ruff and ty (cargo-dist releases, VS Code extension bundling platform binaries).
Versions: docs/ARCHITECTURE.md "Dependencies".

## Goals / Non-Goals
**Goals:** one-step install everywhere; reproducible benchmark claims. **Non-Goals:** paid code signing before income.

## Decisions
1. **cargo-dist** (`dist` profile) for binaries, installers (shell, powershell, npm, homebrew), sha256 checksums and
   GitHub artifact attestations from one config.
2. **PyPI** via maturin with `bindings = "bin"` (as ruff does) for uvx and pre-commit users.
3. **VS Code:** platform-specific VSIX per target with the binary inside; contributes the same `yaml.*` settings as
   redhat.vscode-yaml so existing user settings work. On activation, if redhat.vscode-yaml is enabled, it does not
   start a server and offers to disable Red Hat's extension for the workspace. Publish to Marketplace and Open VSX.
   `editors/vscode` brings Node and a `package.json` into this repo's CI; its job runs only when `editors/` changes.
4. **Zed:** extension that downloads the matching GitHub release binary.
5. **Claude Code plugin** registering `oxyaml --stdio` as the YAML LSP.
6. **winget** manifest generated from the release.
7. **crates.io:** publish the binary crate (making its dependencies publishable) or keep `publish = false` and rely on
   the installers; decide here.

## Risks / Trade-offs
- [Windows Defender flags new binaries] → publish via Marketplace VSIX and winget; consider SignPath free OSS signing.
