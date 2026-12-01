# Status

Current milestone: **M0 foundation** (not started). Next action: `openspec-apply-change m0-foundation`.

## Measured numbers
Machine: the owner's Linux x86-64 workstation, 2026-12-01. Oracle: yaml-language-server 2.0.0 on Node v24.21.0.
Inputs from `node tools/bench/gen.mjs`; command per row: `node tools/bench/drive.mjs "<server cmd>" <file> file://<deployment.json>`.

| Server | File | init | open→diag | edit→diag (avg of 10) | completion | peak RSS | caught `replicas: "bad"` |
|---|---|---|---|---|---|---|---|
| yls 2.0.0 | small (500 lines) | 425 ms | 1.4–2.1 s | 244–259 ms | 14–16 ms | 122 MB | yes |
| yls 2.0.0 | big (50k lines) | 425 ms | 3.8 s | 2,156 ms | 107 ms | 1,239 MB | yes |
| rlsp-yaml 0.14.0 | small | 2 ms | 4 ms | 3.5 ms | 0.7 ms | 8 MB | **no** (+180 false style warnings) |
| rlsp-yaml 0.14.0 | big | 2 ms | 392 ms | 320 ms | 25 ms | 145 MB | not checked |
| oxyaml | — | — | — | — | — | — | — |

## Parity
Not measured yet (harness is built in M0).

## Token use per milestone
| Milestone | Opus | Sonnet | Notes |
|---|---|---|---|
