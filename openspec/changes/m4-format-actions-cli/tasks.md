# Tasks

## 1. Formatting
- [ ] 1.0 Add parity categories `formatting`, `on-type`, `code-actions`, `code-lens` and record the oracle; verify `node tools/parity/run.mjs --set all --category formatting` records results.
- [ ] 1.1 Evaluate `pretty_yaml` against the oracle's Prettier output on the corpus; adopt it with adjustments or write our printer, and record the decision in design.md; verify the formatting parity category meets its gate in docs/PLAN.md.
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
