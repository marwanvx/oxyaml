# Status

Current milestone: **M4 `m4-format-actions-cli`**. Next action: M4 1.1b.6 (formatting request), 2.1+2.3 (code actions merge), 3.3 (hooks), then 4.1

## Measured numbers
Owner's Linux x86-64 workstation, 2026-12-01; oracle yls 2.0.0 on Node v24.21.0. Budgets: [docs/PLAN.md](docs/PLAN.md#performance-budgets).
Inputs: `node tools/bench/gen.mjs` (writes `tools/bench/results/`). Per row: `node tools/bench/drive.mjs tools/bench/results/<small|big>.yaml tools/bench/results/deployment.json -- <server>`,
server = `node tools/oracle/node_modules/yaml-language-server/bin/yaml-language-server --stdio` or `target/release/oxyaml --stdio` (after `cargo build --release`).
Peak RSS = kernel high-water mark (`VmHWM`).

| Server | File | init | open→diag | edit→diag (avg of 10) | completion (single request) | peak RSS | caught `replicas: "bad"` |
|---|---|---|---|---|---|---|---|
| yls 2.0.0 | small (500 lines) | 443 ms | 1,376 ms | 264 ms | 22 ms | 124 MB | yes |
| yls 2.0.0 | big (50k lines) | 460 ms | 3,608 ms | 2,394 ms | 135 ms | 1,288 MB | yes |
| rlsp-yaml 0.14.0 | small | 2 ms | 4 ms | 3.5 ms | 0.7 ms | 8 MB | **no** (+180 false style warnings) |
| oxyaml (M1, syntax only, 3 runs) | small | 3.2 ms | 3.0–3.3 ms | 2.5–2.8 ms | — | 14.1 MB | no (M2) |
| oxyaml (M1, syntax only, 3 runs) | big | 2.6 ms | 255–268 ms | 267–280 ms | — | 903 MB | no (M2) |
| oxyaml (M2, schemas, 3 runs, 2026-12-03) | small | 3.1–3.4 ms | 591–646 ms | 10.2–10.3 ms | — | 24.6 MB | yes |
| oxyaml (M2, schemas, 3 runs, 2026-12-03) | big | 2.4–2.6 ms | 1,135–1,159 ms | 462–468 ms | — | 867–913 MB | yes |

### M3 request latency (2026-12-03)

Owner's Linux x86-64 workstation (Intel Core i7-2600), with the oracle and Node versions above.
Using the benchmark commands above, run 10 serial sessions per server and file with the same generated input
and schema. For yls, the server command on this worktree was
`node /home/marwan/oxyaml/tools/oracle/node_modules/yaml-language-server/bin/yaml-language-server --stdio`.
Each session gives one completion and one hover round trip after open and 10 incremental edits. p50 is the
median and p95 is nearest rank (the slowest of 10).

| File | Request | oxyaml p50/p95 (ms) | yls p50/p95 (ms) | oxyaml vs [budget](docs/PLAN.md#performance-budgets) |
|---|---|---:|---:|---|
| small | completion | 2.1 / 2.9 | 28.3 / 29.8 | both within |
| small | hover | 1.2 / 1.4 | 3.3 / 4.4 | both within |
| big | completion | 2.7 / 3.5 | 122.8 / 135.3 | both within |
| big | hover | 0.9 / 1.5 | 3.6 / 4.0 | both within |

### M4 `oxyaml check` throughput (2026-12-03)

Owner's workstation, 3 of 4 cores (`taskset -c 0-2,4-6`), `cargo build --release`, settings file with
`schemaStore.enable = false` and `kubernetesCRDStore.enable = false` (the parity diagnostics settings). The corpus
has 4,202 YAML files, not the 10,000 the budget names.

| Run | Files | Wall time |
|---|---:|---:|
| `oxyaml check --config offline.toml tools/corpus/data` (2 runs) | 4,202 | 4.96–5.05 s (user 7.5 s, peak RSS 479 MB) |
| `node tools/parity/run.mjs --set full --category diagnostics --live -- target/release/oxyaml --stdio` (yls plus oxyaml) | 3,953 | 82 s |

About 16× less wall time per file than yls (budget: 50×, a gate at M5). Wall time is not CPU-bound: `schemastore/`
takes 4.4 s of the 5 s, of which the CircleCI tests (modeline schema on raw.githubusercontent.com, fetched again every
run) take 1.6–1.8 s and five Kestra schemas take about 1.1 s CPU each to compile (in parallel: 1.5 s wall). See M5 work
below.

## Open performance work (M5)
- **CLI throughput** (M4 numbers above): 16× vs the 50× budget. A fresh run refetches remote modeline schemas and recompiles every schema; use the disk cache when fresh and cache compiled schemas, then find the serial wait (wall 5 s vs 7.5 s CPU on 6 threads).
- **Schema load** (M2 numbers above): open→diag on small is ~600 ms, almost all of it compiling the 665 KB Kubernetes schema on
  first use; budget 15 ms assumes a cached schema, so cache the compiled schema (per URI + content hash). Big edit→diag 465 ms vs 60 ms:
  full re-validation on every edit.
- **Parse** (budget 20 ms on big): whole parse 144–150 ms, CST build + drop 57–62 ms, 653.4M Ir
  (`target/release/examples/dump run tools/bench/results/big.yaml` after `cargo build --release -p oxyaml_syntax --example dump`;
  Ir: `cargo bench -p oxyaml_benchmark`). The CST build is instruction-bound (~190 Ir/byte at ~1 IPC): fewer instructions in
  `Parser::step`/`next`, `token_type` and the lexer's line slicing, not a new layout. Unmerged branch `wip/m1-1.7-parse-perf` targets compose.
- **Memory** (budget 150 MB on big): one parse peaks at 139 MB; the server's 903 MB is glibc keeping one arena per worker thread.
  Same drive command, allocator via env: glibc `MALLOC_ARENA_MAX=1` 216/190 ms, 139 MB; jemalloc (decay 0) 213/266 ms, 131 MB;
  mimalloc default 142/179 ms, 263–279 MB (open→diag/edit→diag, RSS on big). None wins both, so first shrink the tree and AST
  (~100 bytes per input byte), then pick the allocator.

## Open infra work (repo public since 2026-12-02: Actions minutes are free, runners 4 vCPU/16 GB)
Done: branch protection on main (8 required checks, no force push), auto-merge allowed, branches deleted on merge, secret
scanning + push protection, Dependabot alerts and security fixes, private vulnerability reporting, CodeQL default setup.
Next, after CI is green again (fix/ci PR): (1) `cargo xtask done` pushes a branch and opens a PR with auto-merge, then
enforce protection for admins too, so a red commit cannot reach main; (2) long jobs run on Actions instead of the owner's
machine: manual fuzz runs (`gh workflow run fuzz.yml`), PR fuzzing with ClusterFuzzLite; (3) faster CI:
mold linker and sccache in ci.yml; (4) ubuntu-24.04-arm in the test matrix (free, a release target). M5: release-plz + dist
with artifact attestations and immutable releases.

## Fuzzing
Policy (2026-12-03): no 1 h gates. The scheduled CI job fuzzes; every hang or crash it finds is fixed at the root and its input kept in
`fuzz/regressions/<target>/`. M2: fuzz_schema found a `$recursiveRef` resolve blow-up (34 s for 823 bytes), fixed by memoizing resolution.
`fuzz/seed.sh && RUSTC_BOOTSTRAP=1 cargo fuzz run fuzz_parse -- -max_total_time=3600 -dict=fuzz/yaml.dict -timeout=10 -rss_limit_mb=2048`
(2026-12-01): 1 h, 266,579 execs, 0 crashes. Open: alias-heavy inputs take 4–6 ms for < 1 KB. The scheduled CI fuzz job has not run yet.

## Parity

M3 release parity (2026-12-03). The `all` column is from this worktree. The `full` column uses the supplied
results from `main`. Every entry is 100%. Build with `cargo build --release` before replaying either set.

```sh
node tools/parity/run.mjs --set all --replay -- target/release/oxyaml --stdio
node tools/parity/run.mjs --set full --replay --category completion --category hover \
  --category definition --category rename --category links -- target/release/oxyaml --stdio
```

| Category | all | full |
|---|---:|---:|
| completion | 793/793 | 3,953/3,953 |
| completion-core | 793/793 | 3,953/3,953 |
| hover | 793/793 | 3,953/3,953 |
| definition | 793/793 | 3,953/3,953 |
| rename | 793/793 | 3,953/3,953 |
| links | 793/793 | 3,953/3,953 |

The same `all` replay passed diagnostics, folding, selection, style-diagnostics and symbols at 793/793 each,
syntax-diagnostics at 754/754, schema-protocol at 4/4 and lifecycle at 3/3. Oxyaml emitted 803 style diagnostics.

Earlier `full` replays (2026-12-02) had 100% syntax-diagnostics, symbols, folding and selection, and 4/4
schema-protocol (`cargo build && node tools/parity/run.mjs --set full --replay -- target/debug/oxyaml --stdio`).
Schema-diagnostics reached 1,093/1,093 with
`node tools/parity/run.mjs --set full --replay --category schema-diagnostics -- target/release/oxyaml --stdio`.
All 710 harvested yls schema fixtures matched (`cargo test -p oxyaml_ide --test yls_schema_fixtures`).

## Token use per milestone

| Milestone | Opus | Sonnet | Codex |
|---|---|---|---|
| M0 | $6.59 | $7.81 (largest: one agent resumed across 5 tasks) | — |
| M1 | not recorded | not recorded | — |
| M2 | owner to fill from `/cost` | — | — |
| M3 | see `/cost` (not available to agents) | — | 3.1 ~293k + 3.2 ~277k tokens (gpt-6.2-sol xhigh), 5.1 ~2.6M session tokens through CI (~86k excluding cached input) |
