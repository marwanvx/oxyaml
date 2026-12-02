# Status

Current milestone: **M2 `m2-schemas`** (started 2026-12-02). Previous: **M1 closed** 2026-12-01 (archived as `openspec/changes/archive/2026-12-01-m1-syntax-and-structure`; exit gate met: syntax-diagnostics, symbols, folding, selection 100% on all and full, 1 h fuzz without crash). Next action: group 1 closed; next chat: task 2.1 (port baseValidator.js and the draft validators on the oxyaml_schema arena)

## Measured numbers
Machine: the owner's Linux x86-64 workstation, 2026-12-01. Oracle: yaml-language-server 2.0.0 on Node v24.21.0.
Inputs from `node tools/bench/gen.mjs` (writes the files and the pinned schema to `tools/bench/results/`).
Command per row: `node tools/bench/drive.mjs <file.yaml> <schema.json> -- <server command...>`, e.g.
`node tools/bench/drive.mjs tools/bench/results/big.yaml tools/bench/results/deployment.json -- node tools/oracle/node_modules/yaml-language-server/bin/yaml-language-server --stdio`.
oxyaml rows: `cargo build --release`, then `node tools/bench/drive.mjs tools/bench/results/small.yaml tools/bench/results/deployment.json -- target/release/oxyaml --stdio` (M0 rows: with `--init-only`).
Peak RSS is the kernel's high-water mark (`VmHWM`) since 2026-12-01 (yls small re-measured: 124.7 MB).
Budgets these are compared against: [docs/PLAN.md](docs/PLAN.md#performance-budgets).

| Server | File | init | open→diag | edit→diag (avg of 10) | completion | peak RSS | caught `replicas: "bad"` |
|---|---|---|---|---|---|---|---|
| yls 2.0.0 | small (500 lines) | 443 ms | 1,376 ms | 264 ms | 22 ms (19 items) | 124 MB | yes |
| yls 2.0.0 | big (50k lines) | 460 ms | 3,608 ms | 2,394 ms | 135 ms | 1,288 MB | yes |
| rlsp-yaml 0.14.0 (old client, full-text edits) | small | 2 ms | 4 ms | 3.5 ms | 0.7 ms | 8 MB | **no** (+180 false style warnings) |
| rlsp-yaml 0.14.0 (old client, full-text edits) | big | 2 ms | 392 ms | 320 ms | 25 ms | 145 MB | not checked |
| oxyaml 0.0.0 (M0, `--init-only`, median of 3) | small | 3.4 ms | — | — | — | 3.7 MB | — (no diagnostics yet) |
| oxyaml 0.0.0 (M0, `--init-only`, median of 3) | big | 2.7 ms | — | — | — | 3.6 MB | — |
| oxyaml 0.0.0 (M1, syntax diagnostics only, 3 runs) | small | 3.2 ms | 3.0–3.3 ms | 2.5–2.8 ms | — (M3) | 14.1 MB | no (schemas: M2) |
| oxyaml 0.0.0 (M1, syntax diagnostics only, 3 runs) | big | 2.6 ms | 255–268 ms | 267–280 ms | — (M3) | 903 MB (139 MB with `MALLOC_ARENA_MAX=1`) | no (schemas: M2) |

## Parser (M0 bake-off)
Chosen: a Rust port of eemeli/yaml 2.8.3 (the oracle's parser); table and reasons in
`openspec/changes/archive/2026-12-01-m0-foundation/design.md` Decision 3. Numbers from the spike on branch `spike/m0-parser-bakeoff`:
`cd spikes/parser-eemeli-port && cargo build --release && ./bench.sh` (timings, RSS) and `node compare.mjs --list` (CST equality).

| Parser | big.yaml parse | small.yaml parse | big RSS | CST equal to the oracle's |
|---|---|---|---|---|
| eemeli/yaml 2.8.3, Node (lexer + parser) | 1,221 ms | 14.3 ms | 84 MB | — |
| Rust port (lexer + parser) | 42 ms (+21 ms tree drop) | 0.42 ms | 55 MB | 4,316 / 4,316 files |

The parse budget is 20 ms (docs/PLAN.md); where it stands after M1: "Parse speed (M1 1.7)".

## Parse speed (M1 1.7)
2026-12-01, bench big.yaml (1.16 MB, 50k lines). Wall time: `cargo build --release -p oxyaml_syntax --example dump && target/release/examples/dump run tools/bench/results/big.yaml` (median of 5 per stage, 3 runs).
Instructions: `cargo bench -p oxyaml_benchmark` (`oxyaml_syntax::parse`: CST, compose, AST, drop).

| | CST build + drop | whole parse | Ir small / big | peak RSS (`dump run`) |
|---|---|---|---|---|
| before 1.7 (heap CST) | 57–62 ms | 178–181 ms | 7.85M / 795.5M | 142 MB |
| after 1.7 (arena CST) | 57–62 ms | 144–150 ms | 6.43M / 653.4M | 139 MB |

Before 1.7 the whole parse split as CST build 39 ms, compose 61 ms, AST 34 ms, CST drop 18 ms, then dropping the documents.
The CST build is instruction-bound: callgrind gives 221M Ir for it on big.yaml (~190 Ir per byte) at about 1 IPC, so the
20 ms budget needs fewer instructions in the lexer/parser hot paths (`Parser::step`/`next`, `token_type` string matching,
the lexer's line slicing), not a different layout. jemalloc via `LD_PRELOAD` was slower than glibc malloc. The unfinished
branch `wip/m1-1.7-parse-perf` (streamed compose, boxed node extras, Fx hashing) targets compose and is not merged.

## Server memory and allocator (M1 4.1, open for M5)
2026-12-01, bench big.yaml, `node tools/bench/drive.mjs tools/bench/results/big.yaml tools/bench/results/deployment.json -- target/release/oxyaml --stdio`
(allocator via env, `LD_PRELOAD` or a temporary `#[global_allocator]` in crates/oxyaml; not committed).

| Allocator | open→diag | edit→diag | peak RSS big | peak RSS small |
|---|---|---|---|---|
| glibc (default) | 255–268 ms | 267–280 ms | 903 MB | 14.1 MB |
| glibc, `MALLOC_ARENA_MAX=1` | 216 ms | 190 ms | 139 MB | — |
| jemalloc, `MALLOC_CONF=dirty_decay_ms:0,muzzy_decay_ms:0` | 213 ms | 266 ms | 131 MB | — |
| mimalloc 0.1.52 (default options) | 142–148 ms | 179–186 ms | 263–279 MB | 46.8 MB |
| mimalloc, `MIMALLOC_PURGE_DELAY=0` | 156 ms | 233 ms | 162 MB | 37.5 MB |
| mimalloc, purge delay 0 + no eager commit | 220 ms | 274 ms | 133 MB | 11.2 MB |

One parse of big.yaml peaks at 139 MB (`dump run`); the server's 903 MB is glibc keeping one arena per worker thread, each
holding the memory of a parse it freed. No allocator wins on both time and memory, so the fix belongs to M5: a smaller composed
tree and AST (about 100 bytes per input byte today; the cached tree of the current version stays resident), then pick the
allocator. Fixed in 4.1: concurrent requests on one version shared nothing (open ran two full parses side by side: didOpen and the
settings revalidation); now one parse per version and options is shared, and a newer diagnostics run cancels the older one.

## Fuzzing (M1 1.5)
`fuzz/seed.sh && RUSTC_BOOTSTRAP=1 cargo fuzz run fuzz_parse -- -max_total_time=3600 -dict=fuzz/yaml.dict -timeout=10 -rss_limit_mb=2048`
(2026-12-01): 1 hour, 266,579 execs (74/s), 0 crashes, corpus 137 seeds → 3,509 units. Run on stable with RUSTC_BOOTSTRAP (nightly install failed: disk full); the scheduled CI job (fuzz.yml, nightly) has not run yet. Slow alias-heavy inputs (4–6 ms for <1 KB) still to examine.

## Parity
M1 (2026-12-01, `node tools/parity/run.mjs --set all|full --replay -- target/debug/oxyaml --stdio`): syntax-diagnostics 754/754 (all), 2,860/2,860 (full); symbols, folding, selection 100% on all (793) and full (3,953); diagnostics incl. schema files 95.6% / 88.0% (the rest is M2 schema work).

Command: `cargo build && node tools/parity/run.mjs --set all --replay --check -- target/debug/oxyaml --stdio`
(set all = smoke 100 + broken 30 + unicode 10 files; recordings of yls 2.0.0 in `tools/parity/recorded/`).

| Category | oxyaml vs oracle | Gate (docs/PLAN.md) |
|---|---|---|
| lifecycle | 3/3 = 100% (after DIFFERENCES entries 1, 3, 4) | M0: equal except DIFFERENCES.md |

## Token use per milestone
| Milestone | Opus | Sonnet | Notes |
|---|---|---|---|
| M0 | $6.59: 73.9k output, 16.5M cache read, 227k cache write | $7.81: 340.9k output, 22.5M cache read, 861k cache write | From `/cost` at the end of the M0 chat (2026-12-01; also includes the post-M0 automation work: `cargo xtask lint`/`done`, parity self-test). Haiku $0.01. Total ≈ $14.41. 110 main requests, 99% of input from cache. Largest Sonnet cost: the server agent resumed across 5.1–5.5 (378 tool calls on a growing context). |
| M1 | read from `/cost` at the end of the M1 chats (an agent cannot run it) | — | Last M1 chat (1.7, 1.8, 2.4, 3.5, 4.1): 5 Sonnet subagents (arena CST, parse cache, refactor audit, refactor apply) plus Opus orchestration; subagent token reports are not the bill (AGENTS.md). |
