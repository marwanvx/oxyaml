# Tasks

## 1. Completion
- [ ] 1.1 Completion context from the tree (key vs value, indentation, inside flow/block, empty line); verify unit tests over yls autoCompletion fixtures.
- [ ] 1.2 Items from `SchemaMatch`: properties, enums, consts, booleans, defaults, examples, defaultSnippets, skeletons; verify completion parity ≥ 97%.
- [ ] 1.3 Settings (completion toggle, disableDefaultProperties, parentSkeletonSelectedFirst, tab sizes); verify scenario tests.
- [ ] 1.4 Latency budget on bench; verify ≤ 5 ms small, ≤ 30 ms big.
- [ ] 1.5 Refactor check.

## 2. Hover
- [ ] 2.1 Hover markdown from schema; verify hover parity ≥ 97%.
- [ ] 2.2 Anchor hover and toggles; verify scenario tests.

## 3. Anchors and links
- [ ] 3.1 Definition and rename for anchors; verify parity on yls definition/rename fixtures.
- [ ] 3.2 Document links; verify links parity.
- [ ] 3.3 Refactor check across oxyaml_ide.

## 4. Status
- [ ] 4.1 STATUS.md parity per category, latency numbers, token use.

## Workflow follow-up
- Archive with `openspec archive m3-completion-hover` when the M3 exit gate is met.
