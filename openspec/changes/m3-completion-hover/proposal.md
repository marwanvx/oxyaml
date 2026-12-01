# Proposal

## Why
Completion and hover are the everyday reason people keep the YAML extension on; with them oxyaml
covers what most users use daily. They reuse the schema matching built in M2.

## What Changes
- Completion: keys, values, enums, consts, booleans, defaults, `defaultSnippets`, parent skeletons,
  `yaml.disableDefaultProperties`, `yaml.suggest.parentSkeletonSelectedFirst`, indentation from
  `[yaml].editor.tabSize`/`editor.tabSize`, completion of `$schema` and modeline URLs.
- Hover: schema title/description/markdownDescription, examples, enum descriptions, schema source
  (`yaml.hoverSchemaSource`), anchors (`yaml.hoverAnchor`).
- Anchors and aliases: go to definition, rename.
- Document links for `$ref`-style and schema URLs as yls provides.

## Capabilities
### New Capabilities
- `completion`
- `hover`
- `anchors`
- `document-links`

### Modified Capabilities
None.

## Impact
oxyaml_ide, oxyaml_server; parity categories completion, hover, definition, rename, links; budgets
completion/hover latency (numbers recorded, gates at M5: docs/PLAN.md). Out of scope: formatting and code actions (M4).
