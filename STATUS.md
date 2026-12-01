# Status

Current milestone: **M0 foundation** (in progress). Next action: task 5.2 (scheduler, cancellation, panic isolation) and 4.2 (parity baseline), in progress; 3.2 after the eemeli-port spike.

## Measured numbers
Machine: the owner's Linux x86-64 workstation, 2026-12-01. Oracle: yaml-language-server 2.0.0 on Node v24.21.0.
Inputs from `node tools/bench/gen.mjs` (writes the files and the pinned schema to `tools/bench/results/`).
Command per row: `node tools/bench/drive.mjs <file.yaml> <schema.json> -- <server command...>`, e.g.
`node tools/bench/drive.mjs tools/bench/results/big.yaml tools/bench/results/deployment.json -- node tools/oracle/node_modules/yaml-language-server/bin/yaml-language-server --stdio`.
Budgets these are compared against: [docs/PLAN.md](docs/PLAN.md#performance-budgets).

| Server | File | init | open→diag | edit→diag (avg of 10) | completion | peak RSS | caught `replicas: "bad"` |
|---|---|---|---|---|---|---|---|
| yls 2.0.0 | small (500 lines) | 443 ms | 1,376 ms | 264 ms | 22 ms (19 items) | 124 MB | yes |
| yls 2.0.0 | big (50k lines) | 460 ms | 3,608 ms | 2,394 ms | 135 ms | 1,288 MB | yes |
| rlsp-yaml 0.14.0 (old client, full-text edits) | small | 2 ms | 4 ms | 3.5 ms | 0.7 ms | 8 MB | **no** (+180 false style warnings) |
| rlsp-yaml 0.14.0 (old client, full-text edits) | big | 2 ms | 392 ms | 320 ms | 25 ms | 145 MB | not checked |
| oxyaml | — | — | — | — | — | — | — |

## Parity
Not measured yet (harness is built in M0).

## Token use per milestone
| Milestone | Opus | Sonnet | Notes |
|---|---|---|---|
