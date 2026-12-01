# Tasks

## 1. Repository and CI
- [ ] 1.1 Confirm the workspace skeleton builds on the CI matrix; verify the GitHub Actions run is green on Linux, macOS and Windows.
- [ ] 1.2 Add `cargo-deny` (licenses, advisories) and `typos` to CI; verify both pass.

## 2. Corpus and oracle
- [ ] 2.1 Write `tools/corpus/fetch.sh` with pinned commits and `tools/corpus/MANIFEST.md`; verify it fetches ≥ 3,000 YAML files and is idempotent.
- [ ] 2.2 Hand-write `tools/corpus/broken/` (30 malformed files) and `tools/corpus/unicode/` (10 files with multibyte characters); verify yls produces diagnostics for every broken file.
- [ ] 2.3 Install the pinned oracle (`npm ci --prefix tools/oracle`) and document it in AGENTS.md commands; verify `yaml-language-server --version` prints 2.0.0.

## 3. Parser bake-off
- [ ] 3.1 Spike each candidate in `spikes/parser-<name>` (not a workspace member): yaml-test-suite pass rate, broken-file recovery, range coverage, time and RSS on bench big.yaml; verify the comparison table is filled in design.md Decision 3.
- [ ] 3.2 Choose the parser (or our own) and record the decision and numbers in design.md and STATUS.md; delete the spikes.

## 4. Parity harness
- [ ] 4.1 Implement `tools/parity/run.mjs` with categories lifecycle, sync and diagnostics, normalization and the recorded-results cache; verify running it on yls against itself reports 100%.
- [ ] 4.2 Add a `parity` CI job (replay mode) that fails on any regression versus `tools/parity/baseline.json`; verify by introducing a deliberate difference on a branch.
- [ ] 4.3 Refactor check: one LSP client module shared by bench and parity.

## 5. Server skeleton
- [ ] 5.1 Implement launch flags, initialize/initialized, shutdown/exit in oxyaml_server; verify the server-lifecycle scenarios with integration tests that spawn the binary.
- [ ] 5.2 Implement the scheduler (local vs background tasks, Arc snapshots, cancellation); verify the cancellation scenario test.
- [ ] 5.3 Implement settings intake with yls defaults (`Settings` struct mirroring `yaml.*`); verify snapshot tests of defaults and of a pulled configuration.
- [ ] 5.4 Implement document sync with `LineIndex` and position-encoding negotiation; verify document-sync scenarios and the sync parity category at 100%.
- [ ] 5.5 Refactor check across oxyaml_server; verify clippy pedantic is clean.

## 6. Benchmarks
- [ ] 6.1 Move bench into CI with `tools/bench/baseline.json` and the 25% relative guard; verify the job runs and records startup time for oxyaml.
- [ ] 6.2 Update STATUS.md with M0 numbers and token use; verify every number has its command.

## Workflow follow-up
- Archive with `openspec archive m0-foundation` when the exit gate in docs/PLAN.md is met.
