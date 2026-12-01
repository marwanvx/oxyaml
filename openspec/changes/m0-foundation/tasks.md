# Tasks

## 1. Repository and CI
- [x] 1.1 Confirm `cargo xtask ci` passes in CI on Linux, macOS and Windows; verify the GitHub Actions run is green.
- [x] 1.2 Confirm the cargo-deny and typos CI jobs pass; verify the same run.

## 2. Corpus and oracle
- [x] 2.1 Write the corpus manifest with pinned commit SHAs and `cargo xtask corpus`; verify it fetches ≥ 3,000 YAML files into `tools/corpus/data/`, a second run downloads nothing, and the CI cache key is the manifest hash.
- [x] 2.2 Commit `tools/corpus/smoke/` (about 100 files across the sources), `tools/corpus/broken/` (30 malformed files) and `tools/corpus/unicode/` (10 files with multibyte characters); verify yls produces diagnostics for every broken file.
- [x] 2.3 Install the pinned oracle; verify `npm ci --prefix tools/oracle` succeeds and `yaml-language-server --version` prints 2.0.0.

## 3. Parser bake-off
- [ ] 3.1 Spike each candidate in `spikes/parser-<name>` (ignored by git): oracle agreement on broken files, yaml-test-suite pass rate, time and RSS on bench big.yaml, range coverage; verify the comparison table is filled in design.md Decision 3.
- [ ] 3.2 Choose the parser (or our own) and record the decision and numbers in design.md and STATUS.md; delete the spikes; verify STATUS.md updated with numbers from the spike commands.

## 4. Parity harness
- [ ] 4.1 Implement `tools/parity/run.mjs` with the lifecycle category, normalization, record and replay modes; verify running it on yls against itself reports 100%.
- [ ] 4.2 Create `tools/parity/baseline.json` with `cargo xtask parity-baseline` (or `run.mjs --record`); verify the file lists every category with its current number.
- [ ] 4.3 Add a `parity` CI job (replay mode, smoke set on PRs) that fails on any regression versus the baseline; verify by introducing a deliberate difference on a branch.
- [ ] 4.4 Refactor check: one LSP client module shared by bench and parity; verify `cargo xtask ci` and both tools run.

## 5. Server skeleton
- [ ] 5.1 Implement launch flags, initialize/initialized, shutdown/exit, serverInfo and per-milestone capabilities; verify the server-lifecycle scenarios with integration tests that spawn the binary, and lifecycle parity equal to the oracle except DIFFERENCES.md entries.
- [ ] 5.2 Implement the scheduler (local vs background tasks, Arc snapshots, cancellation) with `catch_unwind` around every handler; verify the cancellation and panic-isolation scenario tests (a test-only request that blocks, one that panics).
- [ ] 5.3 Implement settings intake with yls defaults (`Settings` in oxyaml_settings); verify snapshot tests of defaults and of a pulled configuration.
- [ ] 5.4 Implement document sync with `LineIndex` and position-encoding negotiation; verify the document-sync scenarios with tests that compare the server's document text after full and incremental edits.
- [ ] 5.5 Logging with `tracing` to stderr and `window/logMessage`, level from `OXYAML_LOG`; verify the logging scenario test.
- [ ] 5.6 Write the tests named in docs/DIFFERENCES.md entries 1, 3, 4 and 5; verify they pass and the entries name them.
- [ ] 5.7 Refactor check across oxyaml_server; verify `cargo xtask ci` and no stringly-typed positions or URIs.

## 6. Status
- [ ] 6.1 Run `tools/bench/drive.mjs` for oxyaml startup on small and big; verify STATUS.md updated with numbers from that command.
- [ ] 6.2 Record M0 token use; verify STATUS.md updated with numbers from the session reports.
