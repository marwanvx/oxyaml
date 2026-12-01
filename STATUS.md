# Status

Current milestone: **M1 `m1-syntax-and-structure` open** (re-planned 2026-12-01). Next action: 1.7 parse speed — resume from branch `wip/m1-1.7-parse-perf` (unfinished, does not build) or restart it; then 1.8/2.4/3.5 refactor checks (add a parse cache per document version), 4.1 status.

## Measured numbers
Machine: the owner's Linux x86-64 workstation, 2026-12-01. Oracle: yaml-language-server 2.0.0 on Node v24.21.0.
Inputs from `node tools/bench/gen.mjs` (writes the files and the pinned schema to `tools/bench/results/`).
Command per row: `node tools/bench/drive.mjs <file.yaml> <schema.json> -- <server command...>`, e.g.
`node tools/bench/drive.mjs tools/bench/results/big.yaml tools/bench/results/deployment.json -- node tools/oracle/node_modules/yaml-language-server/bin/yaml-language-server --stdio`.
oxyaml rows: `cargo build --release`, then `node tools/bench/drive.mjs --init-only tools/bench/results/small.yaml tools/bench/results/deployment.json -- target/release/oxyaml --stdio`.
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

## Parser (M0 bake-off)
Chosen: a Rust port of eemeli/yaml 2.8.3 (the oracle's parser); table and reasons in
`openspec/changes/archive/2026-12-01-m0-foundation/design.md` Decision 3. Numbers from the spike on branch `spike/m0-parser-bakeoff`:
`cd spikes/parser-eemeli-port && cargo build --release && ./bench.sh` (timings, RSS) and `node compare.mjs --list` (CST equality).

| Parser | big.yaml parse | small.yaml parse | big RSS | CST equal to the oracle's |
|---|---|---|---|---|
| eemeli/yaml 2.8.3, Node (lexer + parser) | 1,221 ms | 14.3 ms | 84 MB | — |
| Rust port (lexer + parser) | 42 ms (+21 ms tree drop) | 0.42 ms | 55 MB | 4,316 / 4,316 files |

The parse budget is 20 ms (docs/PLAN.md); M1 moves the CST to a flat arena layout to meet it.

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
