# Design

## Context
See proposal.md. M0 chose a port of eemeli/yaml 2.8.3, the oracle's parser (archive `2026-12-01-m0-foundation` design,
Decision 3); its lexer and CST parser exist on branch `spike/m0-parser-bakeoff` (`spikes/parser-eemeli-port`, CST equal to
eemeli's on 4,316/4,316 files). In yls the pipeline is: `yaml` Parser → Composer (`Document` with `errors`/`warnings`, nodes with
`range`) → `parser/ast-converter.js` (JSON-like AST: object/array/property/string/number/boolean/null with offset/length) →
features. Syntax diagnostics come from `services/yamlValidation.js` (composer errors and warnings, unused anchors, unresolved
aliases, `# yaml-language-server-disable` comments, merge/dedup) and `languageserver/handlers/validationHandlers.js` (warning →
error, duplicates removed). Symbols, folding and selection (`services/documentSymbols.js`, `yamlFolding.js`,
`yamlSelectionRanges.js`) read the converted AST.

## Goals / Non-Goals
**Goals:** the composed document and the converted AST equal yls's, proved by a differential harness before any LSP work;
syntax diagnostics and structure features at parity; no panics; parse time measured against the budget.
**Non-Goals:** schema-aware behaviour, style validators (`yaml.style.*`, `keyOrdering`: M2).

## Decisions
1. **Faithful port, upstream layout.** oxyaml_syntax gets one Rust module per upstream file: `cst` (lexer, parser, tokens, from
   the spike), `compose` (composer, compose-*, resolve-*, util-*), `nodes` (Scalar, YAMLMap, YAMLSeq, Pair, Alias with
   `[start, valueEnd, nodeEnd]` ranges; no JS mutation/toJS API), `schema` (core and yaml-1.1 tags, custom tags), `doc`
   (directives, anchors, `YamlDocument`), `errors` (eemeli's `ErrorCode` and message texts in one place). Each item names
   its upstream function in a doc comment. JS semantics listed in the spike RESULTS.md (UTF-16 `charAt`, `fromCodePoint`
   errors, duplicate-key equality on JS numbers, `parseInt`/`parseFloat`) are reproduced and unit-tested.
2. **Two trees, as in yls.** `YamlDocument` (composer output: contents `Node`, errors, warnings, header comments, CST kept
   for anchors) and the feature tree `AstNode` (port of ast-converter: kinds, offset/length, parent, key/value, alias
   expansion with yls's depth limit). Every feature (symbols, folding, selection; later validation, completion, hover)
   reads `AstNode`; nothing re-derives ranges. `KeyPath` and `ScalarValue` hang off `AstNode`.
3. **Differential harness first** (`tools/syntax-diff`, Node, uses the `yaml` package and yls modules from `tools/oracle`).
   Modes `cst`, `doc` (errors and warnings: code, message, pos; node tree: kind, range, tag, anchor, value) and `ast`
   (converted AST); options `--version 1.1`, `--custom-tags`; sets as in tools/parity plus `--fuzz N` (the spike's mutator).
   The Rust side is an example binary `cargo run -p oxyaml_syntax --example dump`. Byte offsets are compared after
   converting eemeli's UTF-16 offsets. This proves the core on 4,000+ files in seconds; LSP parity then checks the edge.
4. **Messages:** eemeli's texts live only in `errors`; yls's own texts (unused anchor, unresolved alias) only in the
   diagnostics module of oxyaml_ide. Never formatted at call sites.
5. **Positions:** bytes (`TextSize`) everywhere inside; LSP positions only at the server edge through `LineIndex`.
6. **Depth:** the composer and converter recurse like upstream. Deep input must not overflow: background work runs on
   threads with a large stack and a nesting limit returns a diagnostic beyond it (listed in docs/DIFFERENCES.md with a test
   if the oracle behaves otherwise). Fuzzing covers it.
7. **Performance after correctness.** The faithful CST misses the parse budget about 2× (spike). Once the differential
   harness is green, the CST stops allocating per item: done in 1.7 as a `bumpalo` arena (children are `&'a mut Node`,
   lists are arena `Vec`s, freed before the AST is built), which keeps the parser port line for line. Result: parse -18%
   instructions and wall time, but the CST alone did not get faster: it is instruction-bound (~190 Ir per input byte at
   about 1 IPC), so the 20 ms budget needs work on the lexer/parser hot paths, not on layout (STATUS.md). Budgets are
   recorded, gates only at M5 (docs/PLAN.md).
8. **Full reparse per version** (docs/ARCHITECTURE.md); incremental parsing only if the numbers demand it.
9. **Fuzzing:** `cargo-fuzz` target `fuzz_parse` in `fuzz/` (outside the workspace, nightly): arbitrary bytes through
   parse → compose → AST → symbols/folding/selection; scheduled Linux CI job.
10. **Regression guard:** `crates/oxyaml_benchmark` with gungraun instruction counts for parse and syntax diagnostics on bench
    small/big; CI fails beyond a set threshold.

## Risks / Trade-offs
- [Composer port larger than estimated (3,000–3,700 lines)] → split by upstream file across tasks 1.2/1.3; the harness
  localises every diff to a file and code.
- [yls quirks around the parser (header comments, empty-text `{}` wrapping, `isLastLineEmpty` line counter)] → ported in
  task 2.2 with tests; parity shows the rest.
