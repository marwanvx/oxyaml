> Draft — re-plan at milestone start against the archived specs and the M0 parser decision.

# Tasks

## 1. Performance gate
- [ ] 1.1 Budget job in the release workflow on the platform stated in docs/PLAN.md, running `tools/bench/drive.mjs`; verify it fails when a budget is artificially exceeded.
- [ ] 1.2 Profile the slowest path with `samply` on the `profiling` profile and fix until all budgets pass; verify STATUS.md updated with numbers from `node tools/bench/drive.mjs`.

## 2. Release pipeline
- [ ] 2.1 `dist init` with the distribution-spec targets, installers (shell, powershell, npm, homebrew), sha256 checksums and GitHub artifact attestations; verify a dry-run release on a tag in a fork/branch.
- [ ] 2.2 PyPI wheel via maturin `bindings = "bin"`; verify `uvx oxyaml --version`.
- [ ] 2.3 winget manifest; verify `winget install` from the manifest on Windows CI.
- [ ] 2.4 Install smoke tests on Linux/macOS/Windows in CI; verify each installer.
- [ ] 2.5 Refresh the bundled SchemaStore catalog with `cargo xtask catalog` before each release; verify the release checklist runs it and the snapshot date is in the changelog.
- [ ] 2.6 Decide crates.io publishing of the binary (design Decision 7); verify the decision is recorded and `cargo publish --dry-run` matches it.
- [ ] 2.7 Reserve the name `oxyaml` on crates.io, npm and PyPI (public: needs the owner's OK); verify each registry shows the name.

## 3. Editors
- [ ] 3.1 `editors/vscode`: platform-specific VSIX bundling the binary, `yaml.*` settings like redhat.vscode-yaml, coexistence check; verify both VS Code scenarios on a clean profile.
- [ ] 3.2 `editors/zed`: extension downloading the release binary; verify in Zed.
- [ ] 3.3 Claude Code plugin registering `oxyaml --stdio`; verify the Claude Code scenario.
- [ ] 3.4 Docs for Neovim (lspconfig + mason), Helix, Sublime, Emacs; open upstream PRs (mason-registry, nvim-lspconfig doc, helix languages docs); verify each PR link in STATUS.md.

## 4. Launch
- [ ] 4.1 README: benchmark table vs yls with commands, migration guide, feature parity table; CHANGELOG entry for 1.0; verify every number reproduces.
- [ ] 4.2 Launch posts drafted (HN, r/rust, r/kubernetes, r/neovim, r/HelixEditor, Zed discussion #54790, X, V2EX, HelloGitHub); owner approves and decides on making the repo public; verify the approval is noted in STATUS.md.
