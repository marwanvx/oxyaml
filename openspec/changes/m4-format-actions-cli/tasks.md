# Tasks

## 1. Formatting
- [ ] 1.1 Evaluate `pretty_yaml` 0.6 against the oracle's Prettier output on the corpus; adopt it with adjustments or write our printer; verify formatting byte-parity ≥ 98% and record the decision in this change.
- [ ] 1.2 On-type formatting; verify on-type parity on yls fixtures.

## 2. Code actions and lens
- [ ] 2.1 Code actions; verify code-actions parity on yls fixtures and the corpus.
- [ ] 2.2 Code lens; verify parity.
- [ ] 2.3 Refactor check.

## 3. CLI
- [ ] 3.1 `oxyaml check` with config file, gitignore walking (`ignore` crate), parallelism (`rayon`); verify scenario tests.
- [ ] 3.2 JSON and SARIF output; verify SARIF schema validation in tests.
- [ ] 3.3 Pre-commit hook definition (`.pre-commit-hooks.yaml`) and a GitHub Action wrapper; verify in a sample repo.

## 4. Status
- [ ] 4.1 STATUS.md parity, CLI throughput, token use.

## Workflow follow-up
- Archive with `openspec archive m4-format-actions-cli` when the M4 exit gate is met.
