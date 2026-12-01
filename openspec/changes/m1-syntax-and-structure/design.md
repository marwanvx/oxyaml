# Design

## Context
See proposal.md. The parser is chosen in M0 (m0-foundation design, Decision 3). yls builds its tree with eemeli/yaml
and converts it (parser/ast-converter.ts, yaml-documents.ts); symbols, folding and selection are in services/.

## Goals / Non-Goals
**Goals:** one tree type that every feature reads; syntax diagnostics equal to yls; structure features at parity.
**Non-Goals:** schema-aware behaviour.

## Decisions
1. **Message mapping table.** yls messages come from eemeli/yaml error codes. Keep one table mapping our parser's error
   kinds to yls code + message text, tested by parity; never format messages at call sites.
2. **Scalar resolution** follows the YAML 1.2 core schema or 1.1 types per `yaml.yamlVersion`, in one resolver used
   by validation later (`ScalarValue`).
3. **Full reparse per version** (see ARCHITECTURE.md); measure on bench big before considering incremental parsing.
4. **Fuzzing:** `cargo-fuzz` target in `fuzz/` (outside the workspace, nightly) feeding arbitrary bytes through parse → tree →
   symbols/folding/selection; runs as a scheduled Linux CI job.
5. **Regression guard:** `crates/oxyaml_benchmark` with gungraun instruction counts for parse and syntax diagnostics on
   bench small/big; CI fails on a regression beyond a set threshold.

## Risks / Trade-offs
- [Parser error ranges differ from eemeli/yaml] → map ranges in the table; list unavoidable differences in docs/DIFFERENCES.md.
