# oxyaml: guide for contributors and coding agents

oxyaml is a fast YAML language server in Rust, a drop-in replacement for redhat-developer/yaml-language-server
(`yls`, the oracle, pinned in `tools/oracle/package.json`): same `--stdio` command, settings, modelines, diagnostics
and messages, within the [performance budgets](docs/benchmarks.md#performance-budgets), no Node.js.

Read first: [CONTRIBUTING.md](CONTRIBUTING.md), then [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) before touching code.

## Commands
| What | Command |
|---|---|
| Everything CI checks per change (lint, fmt, clippy `-D warnings`, tests) | `cargo xtask ci` |
| Repo checks only (deps table, DIFFERENCES tests, LSP literals, stale paths, pinned actions) | `cargo xtask lint` |
| Prepare a release and its changelogs | `cargo xtask release X.Y.Z` |
| Prune stale build units in `target/` | `cargo xtask gc` |
| Corpus-wide Rust tests (CI parity job) | `cargo test -p <crate> -- --ignored` |
| Instruction-count benchmarks (valgrind; setup: tools/bench/README.md) | `cargo bench -p oxyaml_benchmark`; vs a commit: `tools/bench/compare.sh <base>` |
| Oracle install / corpus fetch | `npm ci --prefix tools/oracle` / `cargo xtask corpus` |
| Parity vs oracle | `node tools/parity/run.mjs` (tools/parity/README.md) |
| Parser vs eemeli/yaml | `node tools/syntax-diff/compare.mjs --mode cst --set full` |
| End-to-end timings and the budget gate | tools/bench/README.md, [docs/benchmarks.md](docs/benchmarks.md) |

## Rules learned (one line each; rewrite, don't append history)
- Parity before speed: a fast server that misses errors is worthless.
- Each fact has one home (budgets and measured numbers: docs/benchmarks.md; dependencies, versions, domain
  types: ARCHITECTURE.md; behaviour differences: DIFFERENCES.md); elsewhere, link to it.
- Expected results come from yls's LSP output, never from a library it uses (it drops and rewrites parser errors).
- Port, don't guess: translate the yls / eemeli/yaml source function by function and port their tests.
- Every guard gets a failure proof whose log shows the expected message, run without local-only state (no
  `node_modules`, no corpus). A check that skips when its inputs are missing must fail instead.
- Differential tests also cover multi-document files and files without a trailing newline.
- Untrusted input (YAML aliases, schema `$ref`s): no recursion without a visited set or a limit; test harness limits
  (stack, timeouts) on CI, not only locally.
- A limit that trips drops the schema silently: size each limit against the largest real schema (Kubernetes
  `all.json` needs ~3.5M resolution steps) and test it; the parity corpus has no `kubernetes` association.
- Tests assert behaviour and ordering, not machine speed: timeouts only catch hangs or quadratic work (generous,
  `OXYAML_TEST_TIMEOUT_SECS`); speed is checked by the bench gate.
- Never point two worktrees at one `CARGO_TARGET_DIR` (cargo hashes workspace members without their path: stale
  binaries, "never executed" tests). After `git worktree move`, `cargo clean -p` every workspace member.
- Disk: `target/` grows by one build unit per commit; `cargo xtask gc` prunes it. `ld … Bus error` = disk full.
- Parity runs on `target/release/oxyaml`: the debug build needs over 10 s for some schemas and the replay timeout turns
  that into false misses (or set `PARITY_DIAGNOSTICS_TIMEOUT_MS=60000`).
- Tests that expect a `file://` schema URI lowercase it on Windows (yls lowercases Windows paths); CI runs Windows.
- Fuzzing: no long fuzz gates; fix each finding at the root and keep its input in `fuzz/regressions/`. Parity waits
  for timed notifications (2 s `yaml/resultLimitReached`) need ≥ 10 s on 4-vCPU CI runners.
- Parity triage: classify mismatches (no oracle result, schema-only, other) before reading a percentage; re-run a lone
  `yaml/resultLimitReached` or debug-build mismatch on an idle machine before triage.
- Performance: profile with callgrind or perf; Ir ÷ wall time near 1 IPC means work, not memory. Measure RSS once
  more with `MALLOC_ARENA_MAX=1` to split live data from allocator retention.
- Long jobs (fuzzing, full parity, cross-OS checks, the bench gate) run on GitHub Actions (`gh workflow run …`).
- A PR job cancelled with zero steps never got a runner: re-run it.
- Releases: `cargo xtask release X.Y.Z`, merge, tag a commit whose main CI passed (a newer push cancels older main runs).
  GITHUB_TOKEN got 403 creating the v1.0.1 release, so release.yml uses `RELEASE_BOT_TOKEN`; follow-up workflows
  start only by dispatch. Snapshots must not contain the crate version.
- Site: `site/` (Astro + Starlight) deploys on push to main; Pagefind's native binary crashes on the owner's old CPU,
  so local previews have no search.
