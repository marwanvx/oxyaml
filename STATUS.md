# Status

Current milestone: **M0 foundation** (in progress). Next action: task 5.7 (refactor check across oxyaml_server), then 6.2.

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
`openspec/changes/m0-foundation/design.md` Decision 3. Numbers from the spike on branch `spike/m0-parser-bakeoff`:
`cd spikes/parser-eemeli-port && cargo build --release && ./bench.sh` (timings, RSS) and `node compare.mjs --list` (CST equality).

| Parser | big.yaml parse | small.yaml parse | big RSS | CST equal to the oracle's |
|---|---|---|---|---|
| eemeli/yaml 2.8.3, Node (lexer + parser) | 1,221 ms | 14.3 ms | 84 MB | — |
| Rust port (lexer + parser) | 42 ms (+21 ms tree drop) | 0.42 ms | 55 MB | 4,316 / 4,316 files |

The parse budget is 20 ms (docs/PLAN.md); M1 moves the CST to a flat arena layout to meet it.

## Parity
Not measured yet (harness is built in M0).

## Token use per milestone
| Milestone | Opus | Sonnet | Notes |
|---|---|---|---|
