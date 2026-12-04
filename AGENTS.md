# oxyaml: rules for agents

oxyaml is a fast YAML language server in Rust, a drop-in replacement for redhat-developer/yaml-language-server
(`yls`, the oracle, pinned in `tools/oracle/package.json`): same `--stdio` command, settings, modelines, diagnostics
and messages, within the budgets in [docs/PLAN.md](docs/PLAN.md#performance-budgets), no Node.js.

Session start: this file → [CONTRIBUTING.md](CONTRIBUTING.md) → `STATUS.md` → `docs/PLAN.md` → the active change in
`openspec/changes/<name>/` (proposal, design, tasks). Before touching code: `docs/ARCHITECTURE.md`.

## Commands
| What | Command |
|---|---|
| Everything CI checks per task (lint, fmt, clippy `-D warnings`, tests) | `cargo xtask ci` |
| Repo checks only (deps table, DIFFERENCES tests, LSP literals, stale paths, pinned actions) | `cargo xtask lint` |
| Finish a task: ci + parity replay, tick, update STATUS.md, commit to a task branch, and open or reuse a PR with auto-merge | `cargo xtask done <task-id> -m "<message>" [--next "<text>"] [--no-push]` |
| Prune stale workspace build and incremental units (> 30 min) across worktrees | `cargo xtask gc` |
| Corpus-wide Rust tests (CI parity job) | `cargo test -p <crate> -- --ignored` |
| Instruction-count benchmarks (valgrind; setup: tools/bench/README.md) | `cargo bench -p oxyaml_benchmark`; vs a commit: `tools/bench/compare.sh <base>` |
| Oracle install / corpus fetch | `npm ci --prefix tools/oracle` / `cargo xtask corpus` |
| Parity vs oracle | `node tools/parity/run.mjs` (tools/parity/README.md) |
| Parser vs eemeli/yaml | `node tools/syntax-diff/compare.mjs --mode cst --set full` |
| End-to-end timings | tools/bench/README.md |
| OpenSpec | `OPENSPEC_TELEMETRY=0 npx -y @fission-ai/openspec@2.2.0 <list\|validate --all --strict\|archive <change>>` |

In every other file, `openspec` means the OpenSpec command above.

## Work loop
- Milestones M0 → M5 are the changes in `openspec/changes/`, worked in order with the `openspec-apply-change` skill.
  A design.md/tasks.md whose first line says "Draft" is re-planned against `openspec/specs/` before its first task.
- Per task: delegate (below) → check → `cargo xtask done`. Tick only when the task's verification command passed.
  `done` commits the whole tree, so never while a subagent is still editing.
- One chat per task group (`## N.` in tasks.md). When a group or milestone closes, or the chat is compacted: update
  STATUS.md, commit, push, stop; the next chat starts with `/oxyaml`.
- A milestone closes when its exit gate in docs/PLAN.md is met: STATUS.md numbers, `openspec archive <change>`, CI green.
- Commits: Conventional Commits, one task each, no AI attribution of any kind. Git identity: `marwanvx`, GitHub noreply email.

## Agents and cost
- The orchestrator (Opus) leads: plans, briefs, checks, merges; it works hands-on only when no agent can. Fully specified
  tasks go to one fresh agent each, never one resumed across tasks, routed by strength: Codex `gpt-6.2-sol` xhigh for ports,
  parity fixes and build/test loops; agy (Gemini 4 Hydrogen) for refactors, test-suite ports, mismatch triage, tasks Sol
  failed, and whenever Sol is at its usage limit; a Sonnet subagent only when both are at their limits. Brief: task id and text, spec section, the exact
  files to read and the yls source to translate, done-criteria, verification command, a cap ("at most ~60 tool calls,
  batch commands"). Report: at most 15 lines, plus every deviation, surprising oracle behaviour and open risk in full.
- Check depth follows what automatic checks cannot see. Code equal to the oracle on a corpus gets its diff stat, API and
  deviations read, no line-by-line review and no reviewer agent. Read in full only what no oracle check reaches
  (concurrency, hostile-input limits, paths no corpus file exercises). `cargo xtask ci` and parity run before every tick.
- Orchestrator turns: one script gathers everything a decision needs; wait for a subagent by ending the turn, never
  with polls. Before a long job, time a small sample. Size a measurement to the decision.
- `cargo xtask ci` stays fast: corpus-wide tests are `#[ignore]` and run in the CI parity job.
- Cost is `/cost`, not subagent token reports (it grows with tool calls × context size). Token use per milestone: STATUS.md.

## Rules learned (add one line the day you learn one; rewrite, don't append history)
- Parity before speed: a fast server that misses errors is worthless.
- Each fact has one home (budgets: PLAN.md; measured numbers: STATUS.md; dependencies, versions, domain types:
  ARCHITECTURE.md; behaviour differences: DIFFERENCES.md); elsewhere, link to it.
- Expected results come from yls's LSP output, never from a library it uses (it drops and rewrites parser errors).
- Every guard gets a failure proof whose log shows the expected message, run without local-only state (no
  `node_modules`, no corpus, no shared target dir). A check that skips when its inputs are missing must fail instead.
- Differential tests also cover multi-document files and files without a trailing newline.
- Untrusted input (YAML aliases, schema `$ref`s): no recursion without a visited set or a limit; test harness limits
  (stack, timeouts) on CI, not only locally.
- Subagents ignore tool-call caps (276, 326, then 277 against a stated hard cap of 150): split work by size (one feature, < ~1 k JS lines per agent) instead of trusting a cap.
- Build hygiene: agents work in fixed slots `~/oxyaml-w1`…`w4`, reused per task (`git clean -fd && git switch -c <branch> origin/main`, then re-link `tools/corpus/data` and `tools/oracle/node_modules`), never fresh worktrees and never `git worktree move` (cargo keeps the old path baked into `env!("CARGO_MANIFEST_DIR")` of fresh-looking workspace crates; after a move, `cargo clean -p` every workspace member), so each slot's `target/` stays warm; sccache (`~/.cargo/config.toml`, `basedirs` in `~/.config/sccache/config`; server `SCCACHE_IDLE_TIMEOUT=0 sccache --start-server`) shares compiled crates across slots (measured 100% hits). Never one target dir for two worktrees (cargo hashes workspace members without their path: stale binaries, "never executed" tests); never a target dir or CARGO_HOME in /tmp (tmpfs = RAM); all builds and agents on 3 of the 4 cores (`taskset -c 0-2,4-6`, CPU 3/7 kept free so the owner's PC does not lag), no `nice`; keep incremental on.
- The repo is public: Actions minutes are free, so long jobs (1 h fuzz, full parity, cross-OS checks) run on GitHub
  (`gh workflow run …`), not on the owner's machine; see STATUS.md "Open infra work".
- Disk: target/ grows by one build unit per worktree and commit (483 stale `oxyaml` units = 17 GB on 2026-12-03); the cure is `cargo xtask gc` (deletes workspace-crate `build/` and `incremental/` entries older than 30 min across worktrees, also run by `cargo xtask done`), not slower builds, and `profile.dev` keeps debug info small. After a merge, reset each slot (`git switch --detach origin/main`, delete merged branches) and delete agent leftovers: everything in `target/` except `debug/`, `release/` and `CACHEDIR.TAG`, plus `tools/parity/out` (4.9 GB on 2026-12-03). `ld … Bus error` = disk full.
- Parity runs on `target/release/oxyaml`: the debug build needs over 10 s for some schemas and the replay timeout turns that into false misses (or set `PARITY_DIAGNOSTICS_TIMEOUT_MS=60000`).
- Tests that expect a `file://` schema URI lowercase it on Windows (yls lowercases Windows paths); CI runs Windows, local runs don't catch it.
- Codex worktrees need `/home/marwan/oxyaml/.git` in `writable_roots` to commit.
- Fuzzing: no long fuzz gates; fix each finding at the root and keep its input in `fuzz/regressions/`. Parity waits for timed notifications (2 s `yaml/resultLimitReached`) need ≥ 10 s on 4-vCPU CI runners.
- Parity triage: classify mismatches (no oracle result, schema-only, other) before reading a percentage; re-run a lone
  `yaml/resultLimitReached` mismatch on an idle machine (2 s debounce); a lone debug-build miss under load (folding 792/793 once) is re-run before triage.
- Agent builds fill the disk between `done` runs (0 bytes free on 2026-12-03 with four slots building): run `cargo xtask gc` before each batch of agent launches.
- A PR job that ends cancelled with zero steps never got a runner (macOS queue, three times on 2026-12-03): re-run it, it is not a code failure.
- Open speed: profile one phase by running drive.mjs cut after the phase and after the one before, then subtract the two callgrind runs; a big multi-document file validates its documents on forks of the shared validator and replays them in order (`Validator::validate_ahead`), so keep that path equal to the sequential one (test in `diagnostics/cache.rs`).
- Performance: callgrind (perf is blocked here); Ir ÷ wall time near 1 IPC means work, not memory. Measure RSS once more
  with `MALLOC_ARENA_MAX=1` to split live data from allocator retention.
