# Tasks

## 1. Parser and tree
- [x] 1.1 Move the spike's lexer and CST parser into oxyaml_syntax (`cst`), add the `dump` example and `tools/syntax-diff` (mode `cst`); verify `node tools/syntax-diff/compare.mjs --mode cst --set full` reports 100% and `cargo xtask ci` passes.
- [x] 1.2 Port the composer, nodes, core schema, directives, anchors and errors into `YamlDocument`/`Node`; verify `node tools/syntax-diff/compare.mjs --mode doc --set full` 100% and `--fuzz 100000` with 0 diffs.
- [x] 1.3 YAML 1.1 schema, `ScalarValue` and custom tags (yls tag provider incl. `!include`, the three `yaml.customTags` forms); verify `compare.mjs --mode doc --version 1.1` and `--custom-tags` 100% and unit tests for the three tag forms.
- [x] 1.4 Port yls's ast-converter into `AstNode` with `KeyPath`; verify `node tools/syntax-diff/compare.mjs --mode ast --set full` 100%.
- [x] 1.5 Fuzz target `fuzz_parse` and the scheduled CI job; verify 1 hour without crash (command and corpus size in STATUS.md).
- [x] 1.6 `crates/oxyaml_benchmark` with gungraun benchmarks for parse on bench small/big, wired into CI; verify `cargo bench -p oxyaml_benchmark` runs and the CI job fails on a deliberate slowdown.
- [x] 1.7 Flat CST layout (design Decision 7); verify the three `compare.mjs` modes stay at 100%, and STATUS.md updated with numbers from `cargo bench -p oxyaml_benchmark` and the parse-only big.yaml time.
- [x] 1.9 Harvest the YAML inputs of yls's own test suite (`test/*.test.ts` at the pinned tag) into `tools/corpus/yls-tests/` and the parity sets, re-record every category; verify yls-vs-yls 100% on the new set.
- [x] 1.8 Refactor check (no string paths/positions, one ScalarValue resolver, one message table); verify `cargo xtask ci`.

## 2. Syntax diagnostics
- [x] 2.1 Parity category `diagnostics` (open each file, wait for the diagnostics of that version; schema store off), recorded for the all and full sets; verify yls-vs-yls is 100% (`node tools/parity/run.mjs --live --category diagnostics`).
- [x] 2.2 Port the schema-free part of yls validation (composer errors/warnings with to-line-end ranges, unused anchors, unresolved aliases, disable comments, merge and dedup, warning → error, header comments, whitespace-only text); verify the diagnostics parity category meets its gate in docs/PLAN.md.
- [x] 2.3 Publish on open/change in the negotiated position encoding, with version ordering, cancellation, clearing on close, pull diagnostics when supported, and `yaml.validate` (incl. the `[yaml]` scoped value); verify the yaml-syntax-diagnostics scenario tests and `diagnostics::pull_when_supported`.
- [x] 2.4 Refactor check; list any remaining non-matching class in docs/DIFFERENCES.md with a test; verify `cargo xtask ci`.

## 3. Structure features
- [x] 3.1 Parity categories `symbols` (hierarchical and flat), `folding` (with and without `rangeLimit`) and `selection` (deterministic position sampling), multi-document files included, recorded for all and full; verify yls-vs-yls is 100%.
- [x] 3.2 Document symbols with `yaml.maxItemsComputed` and `yaml/resultLimitReached`; verify the symbols parity category meets its gate.
- [x] 3.3 Folding ranges; verify the folding parity category meets its gate.
- [x] 3.4 Selection ranges; verify the selection parity category meets its gate.
- [x] 3.5 Refactor check across oxyaml_ide; verify `cargo xtask ci`.

## 4. Status
- [ ] 4.1 Parity per category, bench numbers and token use; verify STATUS.md updated with numbers from `node tools/parity/run.mjs` and `node tools/bench/drive.mjs`.
