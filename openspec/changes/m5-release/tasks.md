# Tasks

## 1. Performance gate
- [ ] 1.1 Absolute budget job in CI on a fixed runner type; verify it fails when a budget is artificially exceeded.
- [ ] 1.2 Profile the slowest path with `samply` on the `profiling` profile and fix until all budgets pass; verify STATUS.md table.

## 2. Release pipeline
- [ ] 2.1 `dist init` (cargo-dist 0.34) with the target matrix, installers (shell, powershell, npm, homebrew) and checksums; verify a dry-run release on a tag in a fork/branch.
- [ ] 2.2 PyPI wheel via maturin `bindings = "bin"`; verify `uvx oxyaml --version`.
- [ ] 2.3 Install smoke tests on Linux/macOS/Windows in CI; verify each installer.

## 3. Editors
- [ ] 3.1 `editors/vscode`: platform-specific VSIX bundling the binary, settings contributed like redhat.vscode-yaml; verify on a clean VS Code profile.
- [ ] 3.2 `editors/zed`: extension downloading the release binary; verify in Zed.
- [ ] 3.3 Docs for Neovim (lspconfig + mason), Helix, Sublime, Emacs; open upstream PRs (mason-registry, nvim-lspconfig doc, helix languages docs); verify each PR link in STATUS.md.

## 4. Launch
- [ ] 4.1 README: benchmark table vs yls with commands, migration guide, feature parity table; verify every number reproduces.
- [ ] 4.2 Launch posts drafted (HN, r/rust, r/kubernetes, r/neovim, r/HelixEditor, Zed discussion #54790, X, V2EX, HelloGitHub); owner approves and decides on making the repo public.

## Workflow follow-up
- Archive with `openspec archive m5-release` after 1.0 is published.
