# Status

Current milestone: **M5 `m5-release`**. Next action: owner decisions before the rest of M5: (1) parse budget, option A (tune + per-document reparse, parse-only budget ≤ 100 ms) or B (parser rewrite for 20 ms), see docs/notes/m5-parse.md; groups 4 and 5 wait on it; (2) a test pre-release tag for 6.3/6.4; (3) reserving `oxyaml` on npm/PyPI (6.6) and PyPI trusted publishing; (4) upstream editor PRs (7.4) and launch posts (8.2)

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

### Bench gate (GitHub ubuntu-latest)

The verification run failed four budget checks and uploaded `gate.json` and `gate.md`. [Run 47181545914](https://github.com/marwanvx/oxyaml/actions/runs/47181545914)

```sh
cargo build --release --bin oxyaml
node tools/bench/gen.mjs
node tools/bench/gate.mjs --json tools/bench/results/gate.json -- target/release/oxyaml --stdio
```

Each value is the median of five sessions. Bold values exceed the [performance budgets](docs/PLAN.md#performance-budgets).

| Metric | Small median / budget | Big median / budget |
|---|---:|---:|
| Startup (ms) | 3.2 / 10 | 3.5 / 10 |
| Warm open → diagnostics (ms) | 3.8 / 15 | **373.6** / 250 |
| Edit → diagnostics (ms) | 3.1 / 10 | **320.2** / 60 |
| Completion (ms) | 0.8 / 5 | 1.5 / 30 |
| Hover (ms) | 0.4 / 5 | 0.4 / 30 |
| Peak RSS (MB) | **21.7** / 20 | **526.6** / 150 |

Cold open → diagnostics took 203.2 ms on small and 623.3 ms on big.

### M5 `oxyaml check` throughput (3.4, 2026-12-03)

Baseline `fac710e0`, Rust 1.100.1, owner's Linux x86-64 workstation on CPUs `0-2,4-6`. The 4,202-file
corpus and settings are the same as in M4. The baseline took 2.40 s on the full JSON run with an empty
HTTP cache and 5.84 s on the following text run. The old policy fetched from the network on both runs.

| Baseline input | Wall time (s) |
|---|---:|
| schemastore | 20.54 (remote timeout) |
| CircleCI positive and negative tests | 1.08 |
| Five Kestra test directories | 0.83 |
| argo-cd / openapi-directory | 0.38 / 0.18 |
| home-assistant / helm-charts | 0.04 / 0.03 |
| ansible-examples, k8s-website, kubernetes, vscode, yaml-test-suite | 0.01 each |
| awesome-compose, node, yls-fixtures | < 0.01 each |

`strace -f -tt -T -e trace=futex,connect,poll,ppoll` on the CircleCI input showed one network fetch and five
workers waiting about 1.04 s on the same schema result. A full-corpus `openat`/`futex` trace with the HTTP
cache seeded and `HTTPS_PROXY=http://127.0.0.1:1` showed one load of each of the 257 schema JSON files.
One Rayon worker started all five Kestra compilations in sequence, with peers idle for up to 2.33 s under
tracing. With one file per stealable job, three paired runs with an immediately refused proxy and the same
seeded cache went from 1.77–2.44 s to 1.43–1.53 s.

| Release run | Wall time (s) | Speedup vs recorded 82 s |
|---|---:|---:|
| Empty HTTP cache, 2 runs | 1.83, 19.27 | 44.8×, 4.3× |
| Fresh HTTP cache, immediately after each cold run | 1.62, 1.72 | 50.6×, 47.7× |
| Fresh HTTP cache, one repeat per cache | 1.52, 1.61 | 53.9×, 50.9× |

Median warm wall time was 1.615 s (50.8×). One warm run missed the 1.64 s budget. Warm peak RSS was
470–496 MiB. A separate warm `strace -f -qq -e trace=network` captured zero network syscalls. The
full before/after JSON diff was empty (4,202 files, 958 diagnostics), with 858 errors in text output.

```sh
bench=target/m5-check-throughput
mkdir -p "$bench"
cat > "$bench/offline.toml" <<'EOF'
[yaml.schemaStore]
enable = false
[yaml.kubernetesCRDStore]
enable = false
EOF
taskset -c 0-2,4-6 cargo build --release --locked --bin oxyaml
# Build fac710e0 first and save its binary as "$bench/before" for the comparison.
export XDG_CACHE_HOME
XDG_CACHE_HOME=$(mktemp -d "$PWD/$bench/before-cache.XXXXXX")
taskset -c 0-2,4-6 "$bench/before" check --config "$bench/offline.toml" --format json tools/corpus/data \
  > "$bench/before.json"
for run in 1 2; do
  XDG_CACHE_HOME=$(mktemp -d "$PWD/$bench/cache.XXXXXX")
  printf '%s\n' "$XDG_CACHE_HOME" > "$bench/cache-$run.path"
  for temperature in cold warm; do
    /usr/bin/time -q -f '%e wall %U user %S sys %M KiB RSS' \
      taskset -c 0-2,4-6 target/release/oxyaml check --config "$bench/offline.toml" tools/corpus/data \
      > "$bench/$run-$temperature.txt"
  done
done
for run in 1 2; do
  XDG_CACHE_HOME=$(cat "$bench/cache-$run.path")
  /usr/bin/time -q -f '%e wall %U user %S sys %M KiB RSS' \
    taskset -c 0-2,4-6 target/release/oxyaml check --config "$bench/offline.toml" tools/corpus/data \
    > "$bench/$run-warm-repeat.txt"
done
taskset -c 0-2,4-6 target/release/oxyaml check --config "$bench/offline.toml" --format json tools/corpus/data \
  > "$bench/oxyaml.json"
diff -u "$bench/before.json" "$bench/oxyaml.json"
```

A check exits 1 when it reports errors. For the per-directory sample, use the same timed command with the
baseline binary and each `tools/corpus/data/*` directory in place of `tools/corpus/data`.

## Audit 2026-12-03 (after M4)
Whole-repo audit; all 15 findings fixed and merged (`62f48f0f`), each with a regression test; full parity unchanged (100% every recorded category; a 7-file code-actions timeout burst under load re-ran clean). Measured (`oxyaml check`, release, schemas off): a 50k-key flat map 48.8 s → 0.14 s; a 540 KB one-line flow map 40 s → 0.21 s; cached-catalog startup 355 → 84 ms. New intentional differences: docs/DIFFERENCES.md rows 18–23. Remaining: a schema fetch already in flight holds one fetch worker until its 20 s timeout.

### M5 edit latency (2026-12-03)

Owner's workstation, with inputs from `node tools/bench/gen.mjs` and binaries built using `cargo build --release`.
Paired runs of `taskset -c 0-2,4-6 node tools/bench/gate.mjs -- <release binary> --stdio` compared
`40f5037a` with M5 task 3.2. The gate takes the median of five sessions for each size.

| Metric | Small before → after | Big before → after |
|---|---:|---:|
| edit → diagnostics | 9.4 → 4.9 ms | 412.2 → 241.3 ms |
| warm open → diagnostics | 10.8 → 10.7 ms | 451.3 → 507.1 ms |
| peak RSS | 24.2 → 24.7 MB | 744.1 → 785.9 MB |

The small edit budget passes. The big edit budget remains open for parse-speed work.

## Open performance work (M5)
- **CLI throughput** ([M5 numbers above](#m5-oxyaml-check-throughput-34-2026-12-03)). Median fresh-cache speedup is
  50.8× on the 4,202-file corpus. The slowest warm run was 47.7×. The 10,000-file budget input is still unmeasured.
- **Schema load**. The cold-open breakdown below measures compilation and the remote meta-schema request. The 15 ms
  open→diag budget assumes the running server has already compiled the schema. Big edit→diag at the M4 baseline is
  465 ms vs 60 ms with full re-validation on every edit.
- **Parse** (budget 20 ms on big): whole parse 144–150 ms, CST build + drop 57–62 ms, 653.4M Ir
  (`target/release/examples/dump run tools/bench/results/big.yaml` after `cargo build --release -p oxyaml_syntax --example dump`;
  Ir: `cargo bench -p oxyaml_benchmark`). The CST build is instruction-bound (~190 Ir/byte at ~1 IPC): fewer instructions in
  `Parser::step`/`next`, `token_type` and the lexer's line slicing, not a new layout. Unmerged branch `wip/m1-1.7-parse-perf` targets compose.
- **Memory** (budget 150 MB on big): one parse peaks at 139 MB; the server's 903 MB is glibc keeping one arena per worker thread.
  Same drive command, allocator via env: glibc `MALLOC_ARENA_MAX=1` 216/190 ms, 139 MB; jemalloc (decay 0) 213/266 ms, 131 MB;
  mimalloc default 142/179 ms, 263–279 MB (open→diag/edit→diag, RSS on big). None wins both, so first shrink the tree and AST
  (~100 bytes per input byte), then pick the allocator.

### Cold schema compile (M5 3.3, 2026-12-03)

Linux x86-64, Core i7-2600, Rust 1.100.1, affinity `0-2,4-6`. Baseline `10683962` with the same example added.
The compile times are medians of five fresh release processes. The example includes local file reads and times through
`resolve_schema` returning. Callgrind counts the whole profiling process, including schema drop, without remote I/O.

| Schema | Compile before (ms) | Compile after (ms) |
|---|---:|---:|
| Kubernetes Deployment | 13.4 | 8.4 |
| Kestra 0.18.0 | 620.4 | 265.3 |
| Kestra 0.18.1 | 599.2 | 266.4 |
| Kestra 0.18.2 | 613.1 | 266.8 |
| Kestra 0.18.3 | 624.3 | 267.4 |
| Kestra 0.19.0 | 660.4 | 282.0 |

| Callgrind sample | Before (Ir) | After (Ir) |
|---|---:|---:|
| Kubernetes Deployment | 69,323,027 | 36,187,459 |
| Kestra 0.19.0 | 3,483,903,028 | 1,615,481,507 |

The baseline spent about 24% of instructions discovering child schemas in each sample. The resolver now scans schema
keywords once per visit, traverses borrowed entries in JS order, and shares URI strings. JSONC preprocessing runs only
when plain JSON parsing fails, and meta-schema validation uses one reusable diagnostic pointer buffer.

```sh
cargo build --release -p oxyaml -p oxyaml_schema --bin oxyaml --example compile_schema
cargo build --profile profiling -p oxyaml_schema --example compile_schema
node tools/bench/gen.mjs
# Repeat five times for deployment.json and each tools/corpus/data/schemastore/src/schemas/json/kestra-*.json.
target/release/examples/compile_schema "$schema"
# Profile deployment.json and kestra-0.19.0.json.
valgrind --tool=callgrind --callgrind-out-file=target/schema.callgrind target/profiling/examples/compile_schema "$schema"
callgrind_annotate --inclusive=yes --tree=calling target/schema.callgrind
```

The Deployment schema declares `http://json-schema.org/schema#`. The resolver fetches that alias to infer its draft.
The controlled run seeds the alias response in a worktree-local disk cache and uses an immediately refused proxy.
The server still compiles the Deployment schema on the first open of each process.

| Small file, median of five (ms) | Before | After |
|---|---:|---:|
| Cold open→diag, cached meta-schema | 23.9 (23.0–28.7) | 20.2 (19.4–25.9) |
| Warm open→diag, cached meta-schema | 5.0 | 5.1 |
| Cold open→diag, default HTTP settings | 2,882.8 (1,792.1–18,077.1) | 4,965.7 (2,099.7–20,521.3) |

The default cold-open runs still spend most of their time on the remote draft lookup. Both runs diagnosed the invalid
`replicas` edit and reported zero errors on the initial open.

```sh
node tools/bench/drive.mjs --runs 5 tools/bench/results/small.yaml tools/bench/results/deployment.json -- target/release/oxyaml --stdio
bench_cache="$PWD/target/schema-bench-cache"
mkdir -p "$bench_cache/oxyaml/http"
{ printf '%s\n' 'https://json-schema.org/schema'; curl -fsSL https://json-schema.org/schema; } \
  > "$bench_cache/oxyaml/http/2aacd48a4cf8679e.cache"
XDG_CACHE_HOME="$bench_cache" HTTPS_PROXY=http://127.0.0.1:1 \
  node tools/bench/drive.mjs --runs 5 tools/bench/results/small.yaml tools/bench/results/deployment.json -- target/release/oxyaml --stdio
```

## Open infra work (repo public since 2026-12-02: Actions minutes are free, runners 4 vCPU/16 GB)
Done: branch protection on main (8 required checks, no force push), auto-merge allowed, branches deleted on merge, secret
scanning + push protection, Dependabot alerts and security fixes, private vulnerability reporting, CodeQL default setup.
Since then (M5 1.1–1.3): `cargo xtask done` merges through auto-merge PRs and protection binds admins; an arm64 Linux
test job; fuzzing on Actions (manual and per PR with ClusterFuzzLite).
Since then (M5 6.1): `cargo-dist` 0.34.0 configured in `dist-workspace.toml` and `.github/workflows/release.yml`
(`allow-dirty = ["ci"]`, SHA-pinned actions with version comments, `workflow_dispatch` defaults to plan-only mode)
for all 8 targets (`linux-{gnu,musl}`, `darwin`, `windows-msvc` on x86-64/aarch64), `shell`/`powershell`/`npm`/`homebrew`
(`marwanvx/homebrew-tap`, formula `oxyaml`) installers, `sha256` checksums, and GitHub artifact attestations.
Local verify (`taskset -c 0-2,4-6`): `dist plan`, `dist build --target=x86_64-unknown-linux-gnu --artifacts=local`
(3m 41s, `oxyaml-x86_64-unknown-linux-gnu.tar.xz` 3.2 MB + `.sha256`), and `dist build --artifacts=global` (`oxyaml-installer.sh`,
`oxyaml-installer.ps1`, `oxyaml.rb`, `oxyaml-npm-package.tar.gz`, `sha256.sum`).
M5 6.2 adds PyPI wheels for the same 8 targets with `pyproject.toml` and `build-wheels.yml`. Run the wheel matrix
without publishing via `gh workflow run release.yml --ref m5/pypi -f build-wheels=true`. The release tag job uploads
through PyPI Trusted Publishing. Before the first tag, register `marwanvx/oxyaml`, `release.yml` and environment `pypi`
as the publisher for `oxyaml` (use a pending publisher if the project has yet to be created).
Local smoke commands: `maturin build --release`, then `uvx --from <wheel> oxyaml --version` and
`uvx --from <wheel> oxyaml check <file.yaml>`.
Next: release-plz + publish jobs (winget/npm/tap) and immutable releases.

### CI wall time

Job times are in seconds from `started_at` to `completed_at`. Workflow elapsed time includes runner queues.
The three latest successful `ci.yml` runs on main were [47156886466](https://github.com/marwanvx/oxyaml/actions/runs/47156886466),
[47145699587](https://github.com/marwanvx/oxyaml/actions/runs/47145699587) and
[47123953927](https://github.com/marwanvx/oxyaml/actions/runs/47123953927). CodeQL's Analyze jobs belong to a separate workflow.

The [cold trial](https://github.com/marwanvx/oxyaml/actions/runs/47164577733) and
[warm dispatch](https://github.com/marwanvx/oxyaml/actions/runs/47165426072) used the same commit. Paired cells give
mold with Swatinem's Rust cache, then the same setup with sccache added (trial branch only). The cold trial started with empty Linux Cargo
caches and an empty sccache namespace. In the warm dispatch, runner toolchain fingerprints and failed cache reservations
from the cold trial caused some Cargo restores to miss. macOS and Windows kept their existing cache configuration.

```sh
gh run list --workflow ci.yml --branch main --status success --limit 3 --json databaseId,startedAt,updatedAt,url
gh workflow run ci.yml --ref infra/ci-speed
gh run view "$run_id" --json startedAt,updatedAt
gh api "repos/{owner}/{repo}/actions/runs/$run_id/jobs?per_page=100" \
  --jq '.jobs[] | [.name, .conclusion, ((.completed_at | fromdateiso8601) - (.started_at | fromdateiso8601))] | @tsv'
```

Repeat the dispatch after the first run finishes. Pass each run ID above as `run_id` to collect timings.

| Job | Main runs (newest first) | Main median | Cold trial | Warm dispatch |
|---|---:|---:|---:|---:|
| rust (ubuntu-latest) | 77 / 89 / 85 | 85 | 164 / 168 | 226 / 88 |
| rust (ubuntu-24.04-arm) | — | — | 115 / 177 | 124 / 139 |
| rust (macos-latest) | 199 / 208 / 204 | 204 | 162 | — |
| rust (windows-latest) | 188 / 167 / 265 | 188 | 153 | 147 |
| deny | 50 / 54 / 43 | 50 | 42 | 48 |
| typos | 12 / 16 / 14 | 14 | 13 | 11 |
| corpus | 35 / 37 / 30 | 35 | 39 / 44 | 31 / 34 |
| parity | 124 / 123 / 123 | 123 | 203 / 223 | 200 / 173 |
| bench | 83 / 87 / 71 | 83 | 121 / 145 | 109 / 224 |
| Workflow elapsed | 204 / 216 / 527 | 216 | 228 | — |

Decision: no job got faster. Changing `RUSTFLAGS` for mold invalidates Swatinem's cache key, sccache only helps on a
Cargo cache miss (parity 200 → 173 s, still above the 123 s main median) and slowed bench and corpus. CI keeps Swatinem's
cache alone; only the `ubuntu-24.04-arm` test job was added (a release target, 115–177 s, runs in parallel).

## Fuzzing
Policy (2026-12-03): no 1 h gates. Fix each hang or crash at the root and keep its input in
`fuzz/regressions/<target>/`. The nightly job runs both targets for 1,200 seconds each at 03:17 UTC.
Manual runs default to both targets and accept `target=fuzz_parse` or `target=fuzz_schema` to run one.
Both use `fuzz/yaml.dict`, checked-in seeds and regressions, and upload crash and timeout inputs.
Pull requests run ClusterFuzzLite in code-change mode with AddressSanitizer and a 300-second fuzzing budget.

```sh
gh workflow run fuzz.yml --ref infra/fuzz-actions -f target=all -f seconds=120
gh workflow run fuzz.yml --ref infra/fuzz-actions -f target=clusterfuzzlite
gh workflow run cflite_pr.yml
```

Use the second command to exercise the ClusterFuzzLite job on the feature branch. Direct dispatch
of `cflite_pr.yml` is available once the workflow is on the default branch.

The [2026-12-03 scheduled run](https://github.com/marwanvx/oxyaml/actions/runs/47017774630)
passed `fuzz_parse` and uploaded a `fuzz_schema` timeout.

M2: fuzz_schema found a `$recursiveRef` resolve blow-up (34 s for 823 bytes), fixed by memoizing resolution.
`fuzz/seed.sh && RUSTC_BOOTSTRAP=1 cargo fuzz run fuzz_parse -- -max_total_time=3600 -dict=fuzz/yaml.dict -timeout=10 -rss_limit_mb=2048`
(2026-12-01): 1 h, 266,579 execs, 0 crashes. Open: alias-heavy inputs take 4–6 ms for < 1 KB.

## Parity

M4 release parity (2026-12-03), every category, `cargo build --release` first:

```sh
node tools/parity/run.mjs --set all --replay -- target/release/oxyaml --stdio
node tools/parity/run.mjs --set full --replay -- target/release/oxyaml --stdio
```

| Category | all | full |
|---|---:|---:|
| diagnostics | 793/793 | 3,953/3,953 |
| syntax-diagnostics | 754/754 | 2,860/2,860 |
| schema-diagnostics | — | 1,093/1,093 |
| style-diagnostics | 793/793 | not recorded |
| completion, completion-core, hover, definition, rename, links | 793/793 each | 3,953/3,953 each |
| symbols, folding, selection | 793/793 each | 3,953/3,953 each |
| formatting (default, custom, disabled) | 793/793 | 3,953/3,953 |
| on-type | 793/793 | 3,953/3,953 |
| code-actions | 793/793 | 3,953/3,953 |
| code-lens | 793/793 | 3,953/3,953 |
| schema-protocol, lifecycle | 4/4, 3/3 | 4/4, 3/3 |

Formatter vs the oracle's Prettier 3.10.1 on every variant (`cargo build --release -p oxyaml_ide --example format_probe`,
`node tools/parity/format-probe.mjs target/release/examples/format_probe`): 793/793 and 3,953/3,953 per variant, same
rejected files (101 and 97); default on `all` 79 ms vs Prettier's 1,177 ms. Prettier's own YAML tests: 1,432/1,432
(`cargo test -p oxyaml_ide --test prettier_yaml`). All 710 harvested yls schema fixtures match
(`cargo test -p oxyaml_ide --test yls_schema_fixtures`).

## Token use per milestone

| Milestone | Opus | Sonnet | Codex |
|---|---|---|---|
| M0 | $6.59 | $7.81 (largest: one agent resumed across 5 tasks) | — |
| M1 | not recorded | not recorded | — |
| M2 | owner to fill from `/cost` | — | — |
| M3 | see `/cost` (not available to agents) | — | 3.1 ~293k + 3.2 ~277k tokens (gpt-6.2-sol xhigh), 5.1 ~2.6M session tokens through CI (~86k excluding cached input) |
| M4 | see `/cost` | — | ~1.9M tokens over 11 gpt-6.2-sol xhigh runs (3 cut short by the usage limit); agy (Gemini 4 Hydrogen) 8 runs, no token report |
