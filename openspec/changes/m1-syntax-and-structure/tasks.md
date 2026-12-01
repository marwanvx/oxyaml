# Tasks

## 1. Tree
- [ ] 1.1 Wrap the chosen parser in oxyaml_syntax: `YamlDocument`, `Node`, `KeyPath`, `ScalarValue` (1.1 and 1.2 core schema); verify insta snapshots over tools/corpus/broken and unicode.
- [ ] 1.2 Custom tag handling per `yaml.customTags`; verify unit tests for the three tag forms.
- [ ] 1.3 Fuzz target `fuzz_parse` and the scheduled CI job; verify 1 hour without crash (record the command and corpus size in STATUS.md).
- [ ] 1.4 `crates/oxyaml_benchmark` with gungraun benchmarks for parse on bench small/big, wired into CI; verify `cargo bench -p oxyaml_benchmark` runs and the CI job fails on a deliberate slowdown.
- [ ] 1.5 Refactor check (no string paths/positions, one ScalarValue resolver); verify `cargo xtask ci`.

## 2. Syntax diagnostics
- [ ] 2.1 Map parser errors to yls messages/ranges/severity/source; verify the syntax-diagnostics parity category meets its gate in docs/PLAN.md.
- [ ] 2.2 Publish on open/change in the negotiated position encoding, with version ordering, cancellation, clearing on close, pull diagnostics when supported, and the `yaml.validate` toggle; verify the yaml-syntax-diagnostics scenario tests and `diagnostics::pull_when_supported`.
- [ ] 2.3 Refactor check; list any remaining non-matching class in docs/DIFFERENCES.md with a test; verify `cargo xtask ci`.

## 3. Structure features
- [ ] 3.1 Document symbols (hierarchical and flat) with maxItemsComputed and `yaml/resultLimitReached`; verify the symbols parity category meets its gate.
- [ ] 3.2 Folding ranges; verify the folding parity category meets its gate.
- [ ] 3.3 Selection ranges; verify the selection parity category meets its gate.
- [ ] 3.4 Extend tools/parity with the syntax-diagnostics, symbols, folding and selection categories (deterministic position sampling, multi-document files included); verify yls-vs-yls is 100%.
- [ ] 3.5 Refactor check across oxyaml_ide; verify `cargo xtask ci`.

## 4. Status
- [ ] 4.1 Parity per category, bench numbers and token use; verify STATUS.md updated with numbers from `node tools/parity/run.mjs` and `node tools/bench/drive.mjs`.
