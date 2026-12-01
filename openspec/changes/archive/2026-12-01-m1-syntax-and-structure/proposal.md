# Proposal

## Why
Syntax errors, outline, folding and smart selection are what every YAML user sees first, need no
schemas, and exercise the parser and tree on the whole corpus. Shipping them first proves the
architecture and gives the first usable build (Neovim/Helix users can switch for these features).

## What Changes
- Parse each document version into the lossless tree chosen in M0; multi-document files; YAML 1.2
  (default) and 1.1 via `yaml.yamlVersion`; `yaml.customTags`.
- Syntax diagnostics matching yls (ranges, messages, severities, source).
- `textDocument/documentSymbol`, `foldingRange`, `selectionRange` with `yaml.maxItemsComputed`.
- Fuzz targets for the parser and tree; no panics.
- Diagnostics ranges in the negotiated position encoding, cleared on close, never published for a stale version; `yaml.validate`.
- `yaml/resultLimitReached` notification when symbols or folding are truncated.
- Instruction-count benchmarks (`crates/oxyaml_benchmark`, gungraun) as the CI regression guard.

## Capabilities
### New Capabilities
- `yaml-syntax-diagnostics`: reporting YAML syntax problems.
- `document-structure`: outline, folding and selection ranges.

### Modified Capabilities
None.

## Impact
oxyaml_syntax, oxyaml_ide, oxyaml_server; parity categories syntax-diagnostics, symbols, folding,
selection; budgets parse, open→diag and edit→diag without schema (numbers recorded, gates at M5: docs/PLAN.md). Out of scope: schemas, completion, hover.
