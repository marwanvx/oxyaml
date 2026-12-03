# Tasks

## 1. Oracle first
- [x] 1.1 Parity categories `completion`, `hover`, `definition`, `rename`, `links` (positions per design Decision 3), recorded for sets all and full plus the schemastore inputs of `schema-diagnostics`; verify `node tools/parity/run.mjs --set all --record` and a live yls-vs-yls run at 100%.

## 2. Schema match and hover
- [x] 2.1 `SchemaMatch`: port yls `getMatchingSchemas` (baseValidator.js) into oxyaml_schema's validator (focus offset, exclude node, `didCallFromAutoComplete`); verify unit tests from yls's hover/completion cases.
- [x] 2.2 Hover markdown from schema (yamlHover.js: title, description/markdownDescription, enums, examples, `yaml.hoverSchemaSource`, anchor hover with `yaml.hoverAnchor`, `yaml.hover` off); verify the hover parity category meets its gate.

## 3. Completion
- [x] 3.1 Completion context and property items (yamlCompletion.js: doComplete, getPropertyCompletions, skeletons, `disableDefaultProperties`, `parentSkeletonSelectedFirst`, tab sizes, `yaml.completion` off); verify key positions of the completion category.
- [x] 3.2 Value items (getValueCompletions: enums, consts, booleans, defaults, examples, defaultSnippets, `$schema` and modeline URLs); verify the completion parity category meets its gate.
- [ ] 3.3 Refactor check; verify `cargo xtask ci` and one completion-context type shared by completion and hover.

## 4. Anchors and links
- [x] 4.1 Definition and rename for anchors (yamlDefinition.js, yamlRename.js); verify the definition and rename categories (until 1.1 lands: oracle LSP comparison over set all, 1,479/1,479 positions).
- [x] 4.2 Document links (yamlLinks.js); verify the links category (until 1.1 lands: oracle LSP comparison over set all, 793/793).

## 5. Status
- [ ] 5.1 Completion/hover latency, parity per category and token use; verify STATUS.md updated with numbers from `node tools/bench/drive.mjs` and `node tools/parity/run.mjs`.
