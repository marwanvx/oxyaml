# Status

Current milestone: **M2 `m2-schemas` done 2026-12-03** (archived; M1 archived 2026-12-01). Next action: 3.2 value completions (Sol, branch m3/completion-values)

## Measured numbers
Owner's Linux x86-64 workstation, 2026-12-01; oracle yls 2.0.0 on Node v24.21.0. Budgets: [docs/PLAN.md](docs/PLAN.md#performance-budgets).
Inputs: `node tools/bench/gen.mjs` (writes `tools/bench/results/`). Per row: `node tools/bench/drive.mjs tools/bench/results/<small|big>.yaml tools/bench/results/deployment.json -- <server>`,
server = `node tools/oracle/node_modules/yaml-language-server/bin/yaml-language-server --stdio` or `target/release/oxyaml --stdio` (after `cargo build --release`).
Peak RSS = kernel high-water mark (`VmHWM`).

| Server | File | init | open→diag | edit→diag (avg of 10) | completion | peak RSS | caught `replicas: "bad"` |
|---|---|---|---|---|---|---|---|
| yls 2.0.0 | small (500 lines) | 443 ms | 1,376 ms | 264 ms | 22 ms | 124 MB | yes |
| yls 2.0.0 | big (50k lines) | 460 ms | 3,608 ms | 2,394 ms | 135 ms | 1,288 MB | yes |
| rlsp-yaml 0.14.0 | small | 2 ms | 4 ms | 3.5 ms | 0.7 ms | 8 MB | **no** (+180 false style warnings) |
| oxyaml (M1, syntax only, 3 runs) | small | 3.2 ms | 3.0–3.3 ms | 2.5–2.8 ms | — (M3) | 14.1 MB | no (M2) |
| oxyaml (M1, syntax only, 3 runs) | big | 2.6 ms | 255–268 ms | 267–280 ms | — (M3) | 903 MB | no (M2) |
| oxyaml (M2, schemas, 3 runs, 2026-12-03) | small | 3.1–3.4 ms | 591–646 ms | 10.2–10.3 ms | — (M3) | 24.6 MB | yes |
| oxyaml (M2, schemas, 3 runs, 2026-12-03) | big | 2.4–2.6 ms | 1,135–1,159 ms | 462–468 ms | — (M3) | 867–913 MB | yes |

## Open performance work (M5)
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
`cargo build && node tools/parity/run.mjs --set <all|full> --replay [--category <c>] -- target/debug/oxyaml --stdio` (2026-12-02):
syntax-diagnostics, symbols, folding, selection 100% on all (793) and full (3,953); diagnostics incl. schema files 793/793 = 100% (all);
schema-diagnostics 1,093/1,093 = 100% (full, `target/release/oxyaml`: the debug build hits the replay timeout).
schema-protocol 4/4 (all, full); style-diagnostics 793/793 (all, 2026-12-03 after 4.2 re-validation: all categories 100%) (all; style rules and keyOrdering on, 803 style diagnostics each side); hover 793/793 (all) and 3,953/3,953 (full; release replay, 2026-12-03); harvested yls schema fixtures 710 equal to the oracle (`cargo test -p oxyaml_ide --test yls_schema_fixtures`).

For M3 task 3.1, completion and completion-core both reached 793/793 (100%) on all and 3,088/3,953 (78.1%) on full.
Measured with `cargo build --release` and
`node tools/parity/run.mjs --set <all|full> --replay --category completion -- target/release/oxyaml --stdio`.

## Token use per milestone (from `/cost`)
| Milestone | Opus | Sonnet |
|---|---|---|
| M0 | $6.59 | $7.81 (largest: one agent resumed across 5 tasks) |
| M1 | not recorded | not recorded |
| M2 | owner to fill from `/cost` | | (from 3.2 on, implementation runs on Codex gpt-6-luna max; Claude only orchestrates)
