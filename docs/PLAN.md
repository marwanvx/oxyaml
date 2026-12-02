# Plan

## Goal
Ship oxyaml 1.0: a drop-in replacement for yaml-language-server (yls) with full feature parity,
within the [performance budgets](#performance-budgets), as one static binary with no Node.js,
distributed to every editor that uses yls today.

## Why this wins
- Demand: yls is used by millions of installs across VS Code, Zed, Neovim, Helix and Sublime, all of
  which need Node.js for it ([RESEARCH.md](RESEARCH.md#demand)).
- Pain: yls takes seconds per edit and over a gigabyte on large files ([STATUS.md](../STATUS.md#measured-numbers)).
- Native competitors are small and incorrect ([RESEARCH.md](RESEARCH.md#competitors-2026-12-01)).

## Strategy (the fast and safe path)
1. **Oracle first.** Before any feature, build the parity harness that drives yls and oxyaml with the
   same LSP requests over a large real corpus and diffs the results. Every feature is "done" by numbers.
2. **Drop-in compatibility.** Same command shape (`oxyaml --stdio`), same settings, same modelines,
   same messages. Switching is changing one binary path, so adoption needs no migration.
3. **Reuse maintained crates for the plumbing**, write our own code only where yls behaviour must be
   matched exactly (the schema validator, completion, hover). Choices: docs/ARCHITECTURE.md "Dependencies".
4. **Vertical milestones** that each ship something usable, in the order users feel it:
   diagnostics → schemas → completion/hover → formatting/actions/CLI → distribution.
5. **Sonnet subagents implement, Opus reviews** (AGENTS.md "Agents and cost").

## Milestones (each is an OpenSpec change in openspec/changes/)
| # | Change | Delivers | Exit gate |
|---|---|---|---|
| M0 | `m0-foundation` | `cargo xtask ci`, oracle + parity harness, corpus (`cargo xtask corpus`), parser bake-off decision, LSP skeleton (launch, initialize, sync, cancellation, panic isolation, shutdown) | harness records yls over the corpus; initialize result equals the oracle's except DIFFERENCES.md entries; sync tests pass; parser chosen with numbers |
| M1 | `m1-syntax-and-structure` | YAML parse → syntax diagnostics; document symbols, folding, selection ranges; YAML 1.1/1.2; custom tags; fuzzing; instruction-count benchmarks | syntax-diagnostic parity ≥ 99%, symbols/folding/selection parity ≥ 99%, no panic in 1 h fuzz |
| M2 | `m2-schemas` | schema association (all yls sources and its custom protocol), loading + cache, validation for all drafts, style rules, multi-root, watched schema files | schema-diagnostic parity ≥ 99% on the corpus; offline mode works |
| M3 | `m3-completion-hover` | completion (keys, values, enums, defaults, snippets, skeletons), hover, anchors (definition, rename, hover), document links | completion parity ≥ 97% (label, kind, insertText, filterText, sortText all equal), hover parity ≥ 97% |
| M4 | `m4-format-actions-cli` | formatting + on-type formatting, code actions, code lens, `oxyaml check` CLI (text/JSON/SARIF) | formatting byte-parity ≥ 98%; CLI scenarios pass |
| M5 | `m5-release` | budgets become gates, cargo-dist releases and installers, editor extensions and docs, 1.0 launch | every budget met; installs verified on every release target |

Parity is measured per category by `tools/parity`; the percentage is "requests whose normalized
result equals the oracle's". Before a milestone closes, every remaining class of non-matching
results is either fixed or listed in docs/DIFFERENCES.md with a test; listed differences are excluded.

## Performance budgets
The single home of every budget. Platform: Linux x86-64 (GitHub `ubuntu-latest` runner or the
owner's machine), `cargo build --release`, inputs from `tools/bench/gen.mjs`, measured with
`tools/bench/drive.mjs` (command form: STATUS.md). yls numbers for comparison: STATUS.md.

| Metric | small (500 lines) | big (50k lines) |
|---|---|---|
| startup to initialize response | ≤ 10 ms | ≤ 10 ms |
| parse only (`cargo bench -p oxyaml_benchmark`; the M0 bake-off before it exists) | — | ≤ 20 ms |
| open → diagnostics (schema cached) | ≤ 15 ms | ≤ 250 ms |
| edit → diagnostics | ≤ 10 ms | ≤ 60 ms |
| completion / hover | ≤ 5 ms | ≤ 30 ms |
| peak RSS | ≤ 20 MB | ≤ 150 MB |
| `oxyaml check`, 10,000 corpus files, schemas cached | at least 50× less wall time than the parity harness collecting the oracle's diagnostics for the same files | |

When budgets bind: they are **gates only at M5**. In M0–M4 each milestone records its numbers in
STATUS.md; from M1, CI guards regressions with gungraun instruction counts (`crates/oxyaml_benchmark`).
`drive.mjs` runs at milestone ends and before each release, not on every PR.

## Size estimate
~12–20 k lines of Rust plus ~10–15 k lines of tests; M0–M2 is about half of it.
Calendar with agents: M0 2–3 days, M1 3–4 days, M2 5–7 days, M3 4–6 days, M4 3–5 days, M5 3–4 days.

## Launch (M5)
Benchmark table at the top of the README (command per number), Show HN, r/rust, r/kubernetes,
r/neovim, r/HelixEditor, the Zed discussion asking for a native YAML server (#54790), X, and the
Chinese channels (V2EX, HelloGitHub, Ruan Yifeng weekly). The repo is public since 2026-12-02 (owner's
call, so `main` could get branch protection); the launch posts stay the owner's call at M5.

## Risks
- **Biome adds schema-aware YAML** → our edge is full yls drop-in parity and Kubernetes/CRD depth; move fast on M2.
- **Parser error recovery differs from yls's parser (eemeli/yaml)** → bake-off criterion 1 is agreement with it on the broken corpus.
- **Parity on oneOf/anyOf error selection is subtle** → port yls's validator logic, not a generic validator; parity harness catches drift.
- **yls changes upstream** → oracle is pinned; bump deliberately, re-record, triage diffs.
- **Agent slop** → refactor step per task, domain types in ARCHITECTURE.md, fresh-context review.
