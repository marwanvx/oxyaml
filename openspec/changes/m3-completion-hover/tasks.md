> Draft — re-plan at milestone start against the archived specs and the M0 parser decision.

# Tasks

## 1. Completion
- [ ] 1.1 Completion context from the tree (key vs value, indentation, inside flow/block, empty line); verify unit tests over yls autoCompletion fixtures.
- [ ] 1.2 Expose `SchemaMatch` (applicable subschemas per node, moved from M2) from the validator, then items from it: properties, enums, consts, booleans, defaults, examples, defaultSnippets, skeletons; verify the completion parity category (label, kind, insertText, filterText, sortText) meets its gate in docs/PLAN.md.
- [ ] 1.3 Settings (completion toggle, disableDefaultProperties, parentSkeletonSelectedFirst, tab sizes); verify scenario tests.
- [ ] 1.4 Refactor check; verify `cargo xtask ci` and one completion-context type shared by completion and hover.

## 2. Hover
- [ ] 2.1 Hover markdown from schema; verify the hover parity category meets its gate.
- [ ] 2.2 Anchor hover and toggles; verify scenario tests.

## 3. Anchors and links
- [ ] 3.1 Definition and rename for anchors; verify parity on yls definition/rename fixtures.
- [ ] 3.2 Document links; verify links parity.
- [ ] 3.3 Refactor check across oxyaml_ide; verify `cargo xtask ci`.

## 4. Status
- [ ] 4.1 Completion/hover latency, parity per category and token use; verify STATUS.md updated with numbers from `node tools/bench/drive.mjs` and `node tools/parity/run.mjs`.
