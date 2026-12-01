# Tasks

## 1. Tree
- [ ] 1.1 Wrap the chosen parser in oxyaml_syntax: `YamlDocument`, `Node`, `KeyPath`, `ScalarValue` (1.1 and 1.2 core schema); verify insta snapshots over tools/corpus/broken and unicode.
- [ ] 1.2 Custom tag handling per `yaml.customTags`; verify unit tests for the three tag forms.
- [ ] 1.3 Fuzz target `fuzz_parse`; verify 1 hour without crash (record the command and corpus size in STATUS.md).
- [ ] 1.4 Refactor check (no string paths/positions, one ScalarValue resolver).

## 2. Syntax diagnostics
- [ ] 2.1 Map parser errors to yls messages/ranges/severity/source; verify syntax-diagnostics parity ≥ 99% on the corpus.
- [ ] 2.2 Publish on open/change with version ordering and cancellation; verify edit→diag on bench small ≤ 10 ms and big ≤ 150 ms (no schema).
- [ ] 2.3 Refactor check; list any intentional difference in docs/DIFFERENCES.md with a test.

## 3. Structure features
- [ ] 3.1 Document symbols (hierarchical and flat) with maxItemsComputed; verify symbols parity ≥ 99%.
- [ ] 3.2 Folding ranges; verify folding parity ≥ 99%.
- [ ] 3.3 Selection ranges; verify selection parity ≥ 99%.
- [ ] 3.4 Extend tools/parity with the three categories (deterministic position sampling); verify yls-vs-yls is 100%.
- [ ] 3.5 Refactor check across oxyaml_ide.

## 4. Status
- [ ] 4.1 STATUS.md: parity per category, bench numbers, token use; verify each number has its command.

## Workflow follow-up
- Archive with `openspec archive m1-syntax-and-structure` when the M1 exit gate is met.
