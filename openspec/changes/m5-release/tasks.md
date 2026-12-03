# Tasks

## 1. Infra
- [x] 1.1 `cargo xtask done` pushes the task branch and opens a PR with auto-merge instead of pushing main; then enforce branch protection for admins; verify a task merges through its PR with all 8 checks.
- [x] 1.2 CI speed: mold linker and sccache in ci.yml, `ubuntu-24.04-arm` in the test matrix; verify CI wall time before/after in STATUS.md.
- [x] 1.3 Fuzzing on Actions: manual `gh workflow run fuzz.yml` and PR fuzzing with ClusterFuzzLite; verify one run of each.

## 2. Performance gate
- [x] 2.1 `drive.mjs` warm-open measurement and `--runs N` medians, plus `tools/bench/gate.mjs` comparing against docs/PLAN.md budgets (Decision 1); verify it fails naming the metric when a budget is artificially lowered.
- [ ] 2.2 `bench-gate` workflow on `ubuntu-latest` (manual and release tags); verify a run link and its numbers in STATUS.md.

## 3. Schema and edit speed
- [ ] 3.1 Compiled-schema cache per `SchemaId` + content hash across documents and settings rebuilds; verify warm open → diagnostics small ≤ 15 ms and parity replay unchanged.
- [ ] 3.2 Per-document validation cache and single line-index rebuild per didChange; verify edit → diagnostics small ≤ 10 ms, big ≤ 60 ms (after group 4 for big) and parity replay unchanged.
- [ ] 3.3 Cold compile: callgrind profile of the Kubernetes and Kestra schemas, fix the top costs; verify cold open → diagnostics small in STATUS.md.
- [ ] 3.4 `oxyaml check` throughput (Decision 4); verify ≥ 50× the harness on the corpus with the STATUS.md commands.

## 4. Parse speed
- [x] 4.1 Callgrind profile of `parse` on big, read `wip/m1-1.7-parse-perf`; checkpoint per Decision 5; verify the plan and numbers in docs/notes/m5-parse.md.
- [ ] 4.2 Implement the plan; verify `cargo bench -p oxyaml_benchmark` and parse ≤ 20 ms on big, syntax parity unchanged.

## 5. Memory
- [ ] 5.1 Shrink tree and AST bytes per input byte; verify peak RSS of one parse in STATUS.md.
- [ ] 5.2 Allocator choice (Decision 6); verify peak RSS small ≤ 20 MB, big ≤ 150 MB with `drive.mjs` and no latency budget lost.

## 6. Release pipeline
- [ ] 6.1 `dist init` with the distribution-spec targets, installers (shell, powershell, npm, homebrew), sha256 checksums and GitHub artifact attestations; verify a dry-run release on a tag in a fork/branch.
- [ ] 6.2 PyPI wheel via maturin `bindings = "bin"`; verify `uvx oxyaml --version`.
- [ ] 6.3 winget manifest; verify `winget install` from the manifest on Windows CI.
- [ ] 6.4 Install smoke tests on Linux/macOS/Windows in CI; verify each installer.
- [ ] 6.5 Decide crates.io publishing of the binary (Decision 13); verify the decision is recorded and `cargo publish --dry-run` matches it.
- [ ] 6.6 Reserve the name `oxyaml` on crates.io, npm and PyPI (public: needs the owner's OK); verify each registry shows the name.

## 7. Editors
- [ ] 7.1 `editors/vscode`: platform-specific VSIX bundling the binary, `yaml.*` settings like redhat.vscode-yaml, coexistence check; verify both VS Code scenarios on a clean profile.
- [ ] 7.2 `editors/zed`: extension downloading the release binary; verify in Zed.
- [ ] 7.3 Claude Code plugin registering `oxyaml --stdio`; verify the Claude Code scenario.
- [ ] 7.4 Docs for Neovim (lspconfig + mason), Helix, Sublime, Emacs; open upstream PRs (mason-registry, nvim-lspconfig doc, helix languages docs); verify each PR link in STATUS.md.

## 8. Launch
- [ ] 8.1 README: benchmark table vs yls with commands, migration guide, feature parity table; CHANGELOG entry for 1.0; verify every number reproduces.
- [ ] 8.2 Launch posts drafted (HN, r/rust, r/kubernetes, r/neovim, r/HelixEditor, Zed discussion #54790, X, V2EX, HelloGitHub); owner approves; verify the approval is noted in STATUS.md.
