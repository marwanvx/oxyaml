# Plan

## Goal
Ship oxyaml 1.0: a drop-in replacement for yaml-language-server (yls) with full feature parity,
at least 20× faster on edits and at least 8× less memory, as one static binary with no Node.js,
distributed to every editor that uses yls today.

## Why this wins (evidence in docs/RESEARCH.md)
- yls: 6.1 M npm downloads/week, Red Hat VS Code YAML extension 30.2 M installs, used by Zed, Neovim, Helix, Sublime.
- Measured on our machine: yls takes 2.2 s per edit and 1.24 GB on a 50k-line file; 250 ms per edit on 500 lines.
- Native competitors are small and incorrect (rlsp-yaml: 12★, misses schema errors; yayamlls: 36★, Flux-focused).

## Strategy (the fast and safe path)
1. **Oracle first.** Before any feature, build the parity harness that drives yls and oxyaml with the
   same LSP requests over a large real corpus and diffs the results. Every feature is "done" by numbers.
2. **Drop-in compatibility.** Same command shape (`oxyaml --stdio`), same settings, same modelines,
   same messages. Switching is changing one binary path, so adoption needs no migration.
3. **Reuse maintained crates for the plumbing**, write our own code only where yls behaviour must be
   matched exactly (the schema validator, completion, hover). Decisions per milestone in each change's design.md.
4. **Vertical milestones** that each ship something usable, in the order users feel it:
   diagnostics → schemas → completion/hover → formatting/actions/CLI → distribution.
5. **Sonnet subagents implement, Opus reviews** (AGENTS.md "Agents and cost").

## Milestones (each is an OpenSpec change in openspec/changes/)
| # | Change | Delivers | Exit gate |
|---|---|---|---|
| M0 | `m0-foundation` | CI, oracle + parity harness, corpus, bench in CI, parser bake-off decision, LSP skeleton (initialize, sync, shutdown) | harness records yls over the corpus; oxyaml passes lifecycle + sync parity; parser chosen with numbers |
| M1 | `m1-syntax-and-structure` | YAML parse → syntax diagnostics; document symbols, folding, selection ranges; YAML 1.1/1.2; custom tags; fuzzing | syntax-diagnostic parity ≥ 99%, symbols/folding/selection parity ≥ 99%, no panic in 1 h fuzz |
| M2 | `m2-schemas` | schema association (settings, modeline, `$schema`, SchemaStore, kubernetes, CRD store, json/schemaAssociations), loading + cache, validation for all drafts, style rules | schema-diagnostic parity ≥ 99% on the corpus; offline mode works |
| M3 | `m3-completion-hover` | completion (keys, values, enums, defaults, snippets, skeletons), hover, anchors (definition, rename, hover), document links | completion label parity ≥ 97%, hover parity ≥ 97% |
| M4 | `m4-format-actions-cli` | formatting + on-type formatting, code actions, code lens, `oxyaml check` CLI (text/JSON/SARIF) | formatting byte-parity ≥ 98%; CLI exit codes and outputs specified |
| M5 | `m5-release` | performance budgets enforced in CI, cargo-dist releases, npm/Homebrew/PyPI installers, VS Code + Zed extensions, Neovim/Helix/mason docs and PRs, README with benchmarks, 1.0 launch | all budgets met on CI; installs verified on Linux/macOS/Windows |

Parity is measured per category by `tools/parity`; the percentage is "requests whose normalized
result equals the oracle's". Intentional differences live in docs/DIFFERENCES.md and are excluded
with a test each.

## Performance budgets (release build, inputs from tools/bench/gen.mjs)
| Metric | small (500 lines) | big (50k lines) |
|---|---|---|
| startup to initialize response | ≤ 10 ms | ≤ 10 ms |
| open → diagnostics (schema cached) | ≤ 15 ms | ≤ 250 ms |
| edit → diagnostics | ≤ 10 ms | ≤ 150 ms |
| completion / hover | ≤ 5 ms | ≤ 30 ms |
| peak RSS | ≤ 20 MB | ≤ 150 MB |

## Size estimate
~12–20 k lines of Rust plus ~10–15 k lines of tests; M0–M2 is about half of it.
Calendar with agents: M0 2–3 days, M1 3–4 days, M2 5–7 days, M3 4–6 days, M4 3–5 days, M5 3–4 days.

## Launch (M5)
Benchmark table at the top of the README (command per number), Show HN, r/rust, r/kubernetes,
r/neovim, r/HelixEditor, the Zed discussion asking for a native YAML server (#54790), X, and the
Chinese channels (V2EX, HelloGitHub, Ruan Yifeng weekly). The repo stays private until M5; making
it public is the owner's call at launch.

## Risks
- **Biome adds schema-aware YAML** → our edge is full yls drop-in parity and Kubernetes/CRD depth; move fast on M2.
- **Parity on oneOf/anyOf error selection is subtle** → port yls's validator logic, not a generic validator; parity harness catches drift.
- **yls changes upstream** → oracle is pinned; bump deliberately, re-record, triage diffs.
- **Agent slop** → refactor step per task, domain types in ARCHITECTURE.md, fresh-context review.
