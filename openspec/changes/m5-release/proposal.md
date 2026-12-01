# Proposal

## Why
Adoption depends on being one command away in every editor that uses yls today, and on proof:
budgets enforced in CI and a benchmark table anyone can reproduce.

## What Changes
- Performance budgets from docs/PLAN.md enforced in CI.
- Releases with cargo-dist: Linux (gnu, musl), macOS (x64, arm64), Windows (x64, arm64) binaries,
  shell/PowerShell installers, npm package (`npx oxyaml`), Homebrew tap, PyPI wheel (for uvx/pre-commit).
- VS Code extension bundling the binary per platform (settings compatible with redhat.vscode-yaml),
  Zed extension, docs and upstream PRs for nvim-lspconfig, mason-registry, Helix languages.toml, Sublime LSP.
- README with the benchmark table and migration guide ("change one path").

## Capabilities
### New Capabilities
- `performance`
- `distribution`

### Modified Capabilities
None.

## Impact
CI, release workflow, editors/ directory, README/docs. Making the repository public is the owner's decision at launch.
