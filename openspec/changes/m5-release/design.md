# Design

## Context
See proposal.md. Patterns to copy: ruff and ty (cargo-dist releases, VS Code extension bundling platform binaries),
rlsp-yaml (Zed extension, Claude Code LSP plugin).

## Goals / Non-Goals
**Goals:** one-step install everywhere; reproducible benchmark claims. **Non-Goals:** paid code signing before income.

## Decisions
1. **cargo-dist 0.34** for binaries, installers (shell, powershell, npm, homebrew) and checksums from one config.
2. **PyPI** via maturin with `bindings = "bin"` (same approach ruff uses) for uvx and pre-commit users.
3. **VS Code:** platform-specific VSIX per target with the binary inside; settings schema copied from redhat.vscode-yaml
   so existing user settings work; publish to Marketplace and Open VSX.
4. **Zed:** extension that downloads the matching GitHub release binary.
5. **Claude Code plugin** registering `oxyaml --stdio` as the YAML LSP (agents benefit from fast diagnostics).

## Risks / Trade-offs
- [Windows Defender flags new binaries] → publish via Marketplace VSIX and winget; consider SignPath free OSS signing.
