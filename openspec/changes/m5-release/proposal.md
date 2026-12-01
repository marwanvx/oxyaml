# Proposal

## Why
Adoption depends on being one command away in every editor that uses yls today, and on proof:
budgets met and a benchmark table anyone can reproduce.

## What Changes
- The performance budgets in docs/PLAN.md become release gates.
- Releases with cargo-dist for every target in the distribution spec, with sha256 checksums and GitHub
  artifact attestations; shell/PowerShell installers, npm package (`npx oxyaml`), Homebrew tap,
  PyPI wheel (uvx/pre-commit), winget.
- VS Code extension bundling the binary per platform (settings compatible with redhat.vscode-yaml,
  coexists with it), Zed extension, Claude Code plugin; docs and upstream PRs for nvim-lspconfig,
  mason-registry, Helix, Sublime LSP and Emacs.
- Bundled SchemaStore catalog refreshed before each release; package names reserved.
- README with the benchmark table and migration guide ("change one path").

## Capabilities
### New Capabilities
- `performance`
- `distribution`

### Modified Capabilities
None.

## Impact
CI, release workflow, editors/ directory, README/docs. Whether the binary crate is published to
crates.io is decided here (today every crate has `publish = false`). Making the repository public is
the owner's decision at launch.
