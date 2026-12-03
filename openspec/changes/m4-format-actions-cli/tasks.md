# Tasks

## 1. Formatting
- [x] 1.0 Add parity categories `formatting`, `on-type`, `code-actions`, `code-lens` and record the oracle; verify `node tools/parity/run.mjs --set all --category formatting` records results.
- [x] 1.1 Evaluate `pretty_yaml` against the oracle's Prettier output on the corpus; decision (design.md Decision 1, docs/notes/m4-format-probe.md): own printer, tuned `pretty_yaml` reached 94.3% default and 90.9% custom against the 98% gate.
- [ ] 1.1b Own formatter over our CST (comment ownership, block-scalar content, flow fit, quotes, prose wrap) behind `textDocument/formatting` with `yaml.format.*`; split into smaller tasks first (one feature per agent); verify `node tools/parity/run.mjs --set all --category formatting --replay -- target/release/oxyaml --stdio` and full ≥ 98% per variant.
- [ ] 1.2 On-type formatting; verify on-type parity on yls fixtures.

## 2. Code actions and lens
- [ ] 2.1 Code actions; verify code-actions parity on yls fixtures and the corpus.
- [ ] 2.2 Code lens; verify parity.
- [ ] 2.3 Refactor check; verify `cargo xtask ci` and that actions and lens share one edit-building helper.

## 3. CLI
- [ ] 3.1 `oxyaml check` with `.oxyaml.toml`/`--config`, gitignore walking, parallelism; verify the cli-check scenario tests.
- [ ] 3.2 JSON and SARIF output; verify SARIF schema validation in tests.
- [ ] 3.3 Pre-commit hook definition (`.pre-commit-hooks.yaml`) and a GitHub Action wrapper; verify in a sample repo.
- [ ] 3.4 Throughput against the oracle via the parity harness on 10,000 corpus files; verify STATUS.md updated with numbers from `time oxyaml check tools/corpus/data` and `node tools/parity/run.mjs`.

## 4. Status
- [ ] 4.1 Parity per category and token use; verify STATUS.md updated with numbers from `node tools/parity/run.mjs`.
