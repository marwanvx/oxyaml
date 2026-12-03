# Tasks

## 1. Formatting
- [x] 1.0 Add parity categories `formatting`, `on-type`, `code-actions`, `code-lens` and record the oracle; verify `node tools/parity/run.mjs --set all --category formatting` records results.
- [x] 1.1 Evaluate `pretty_yaml` against the oracle's Prettier output on the corpus; decision (design.md Decision 1, docs/notes/m4-format-probe.md): own printer, tuned `pretty_yaml` reached 94.3% default and 90.9% custom against the 98% gate.
- [ ] 1.1b Own formatter: a port of Prettier 3.10.1's YAML printer (`~/prettier-src`, tag 3.10.1) over a port of its parser
  yaml-unist-parser 3.2.1 (`~/yaml-unist-parser-src`), in `oxyaml_ide::formatting`; done when 1.1b.1–1.1b.6 are.
  - [ ] 1.1b.1 Doc IR and printer: port `src/document` (builders, printer, utilities the YAML printer uses); verify byte equality with `prettier/doc.js` `printDocToString` on ported doc fixtures.
  - [ ] 1.1b.2 Prettier YAML AST: port yaml-unist-parser transforms, factories and helpers over our CST and composer (Prettier's composer options: strict, `uniqueKeys: false`, merge; a compose error rejects the file); verify AST equality with the oracle's `prettier/plugins/yaml` parser on the corpus.
  - [ ] 1.1b.3 Comment attachment and positions: port `attach.ts` and `update-positions.ts`; verify the same AST check including comments.
  - [ ] 1.1b.4 YAML printer core: port `printer-yaml.js`, `print/{mapping-item,flow-mapping-sequence,misc}.js`, `utilities.js`, `print-preprocess.js`; verify Prettier's `tests/format/yaml` snapshots except block scalars.
  - [ ] 1.1b.5 Block scalars and prose wrap: port `print/block.js` and the block-value line contents; verify the block-folded, block-literal and prose-wrap snapshots.
  - [ ] 1.1b.6 `textDocument/formatting` with `yaml.format.*` (yls `yamlFormatter.js`); verify `node tools/parity/run.mjs --set all --category formatting --replay -- target/release/oxyaml --stdio` and full ≥ 98% per variant.
- [x] 1.2 On-type formatting; verify on-type parity on yls fixtures.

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
