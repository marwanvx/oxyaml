# oxyaml: rules for agents

oxyaml is a fast YAML language server written in Rust. It is a drop-in replacement for
redhat-developer/yaml-language-server (`yls`, the oracle, pinned in `tools/oracle/package.json`):
same `--stdio` command, same `yaml.*` settings, same modelines, same diagnostics and messages,
within the performance budgets in [docs/PLAN.md](docs/PLAN.md#performance-budgets), no Node.js.

Read in this order at the start of every session: this file → [CONTRIBUTING.md](CONTRIBUTING.md)
(lanes, oracle rule, code rules) → `STATUS.md` → `docs/PLAN.md` → `openspec list` → the active
change in `openspec/changes/<name>/`. Read `docs/ARCHITECTURE.md` (crates, domain concepts,
dependencies) before touching code.

## Commands
| What | Command |
|---|---|
| Everything CI checks (lint, fmt, clippy `-D warnings`, tests) | `cargo xtask ci` |
| Repo checks only (deps table, DIFFERENCES tests, LSP literals, stale change paths, pinned actions, `test-requests`, typos/deny if installed) | `cargo xtask lint` |
| Finish a task: ci + parity replay, tick, STATUS.md, commit, push | `cargo xtask done <task-id> -m "<message>" [--next "<text>"] [--no-push]` |
| Build / one test | `cargo build`, `cargo test -p <crate> <name>` |
| Instruction-count benchmarks (needs valgrind, setup: tools/bench/README.md) | `cargo bench -p oxyaml_benchmark`; regression check against a commit: `tools/bench/compare.sh <base-commit>` |
| Release build for numbers | `cargo build --release` (profiles: `Cargo.toml`; `profiling` for flame graphs) |
| Oracle install | `npm ci --prefix tools/oracle` |
| Corpus fetch | `cargo xtask corpus` (built in M0) |
| Parser vs eemeli/yaml | `node tools/syntax-diff/compare.mjs --mode cst --set full` |
| Parity vs oracle | `node tools/parity/run.mjs` (built in M0) |
| End-to-end timings | see `tools/bench/README.md` |
| OpenSpec | `OPENSPEC_TELEMETRY=0 npx -y @fission-ai/openspec@2.2.0 <list\|validate --all --strict\|archive <change>>` |

In every other file, `openspec` means the OpenSpec command above.

## Work loop
- Work the milestone changes in `openspec/changes/` in order (M0 → M5) with the
  `openspec-apply-change` skill; tick a task only when its verification command passed.
- M2–M5 `design.md` and `tasks.md` are drafts. At milestone start, re-plan them against the
  archived specs in `openspec/specs/` and the M0 parser decision, then remove the draft line.
- One chat per task group (a `## N.` section of tasks.md): after every task run `cargo xtask done <id> -m "<message>"`, which verifies, ticks the task, updates STATUS.md "Next action", commits and pushes. It commits the whole tree (`git add -A`), so run it only when no subagent is still editing. When a
  task group or milestone closes or the chat gets compacted, save and stop; the next chat starts with `/oxyaml`.
- Archive as `openspec/config.yaml` (`archive` guidance) says, so `openspec/specs/` always describes what is built.

## Agents and cost
The orchestrating agent (Opus) plans, reviews and integrates. Implementation tasks that are
fully specified go to Sonnet subagents (`model: sonnet`) with a self-contained brief: task id,
spec section, files, done-criteria, commands. Check every subagent result against the spec and the parity numbers before ticking the task
(how deep: "Token discipline"). Report token use per milestone
in STATUS.md.

Commits and PRs: no Co-Authored-By or "Generated with" lines, no AI attribution of any kind.
Git identity is set per repo: `marwanvx` with the GitHub noreply email.

## Token discipline (from the M0 review, 2026-12-01)
- One fresh subagent per task with a short handoff (files, decisions, test names), not one agent resumed
  across tasks: a resumed agent carries its whole history into every new task.
- Ask subagents for reports of at most 15 lines (numbers, decisions, files), but every deviation from the
  spec, every surprising oracle behaviour and every open risk is always listed in full; details stay in files.
- Review only what no automatic check covers. Code that already equals the oracle on a corpus (parity category, oracle dump
  comparison) gets `git diff --stat` and a read of its API and deviations list, no line-by-line review and no extra reviewer agent.
  Read in full only logic the oracle cannot reach (concurrency, limits on hostile input, code paths no corpus file exercises).
  Quality gates never shrink: `cargo xtask ci` and the parity check before every tick.
- Fewer, bigger orchestrator turns: gather everything a decision needs in one script. Wait for a subagent by ending
  the turn (its completion message starts the next one), never with polls that return nothing.
- A subagent brief names the exact files to read and caps the work ("at most ~60 tool calls; batch commands");
  over the cap, it stops and reports what is left.
- `cargo xtask ci` stays fast: corpus-wide tests are `#[ignore]` and run in the CI parity job, which has the corpus.
- Read the cost from `/cost`, not from subagent `subagent_tokens` (M0: reports summed to 853k, the bill was
  22.5M Sonnet cache reads). A subagent's cost grows with tool calls × context size: brief it to batch commands
  in one call and to read only the files it needs.
- Size a measurement to the decision: a spike whose result follows from first principles gets the
  smallest test that confirms it.

## Lessons (append the same day you learn one)
- 2026-12-01: `rlsp-yaml` (Rust) is fast but missed a plain schema type error and reported
  180 false style warnings on a valid file. Speed without parity is worthless; parity first.
- 2026-12-01: an audit found budgets in six files and benchmark numbers in five, already
  disagreeing. Each fact has one home (budgets: PLAN.md, measured numbers: STATUS.md, versions:
  ARCHITECTURE.md); everywhere else links to it.
- 2026-12-01: in yls, a `# yaml-language-server: $schema=` modeline applies only to the YAML document
  (in a multi-document file) whose header comments contain it, not to the whole file. Parity tests
  must cover multi-document files.
- 2026-12-01: yls does not show every eemeli/yaml parser error: it drops `KEY_OVER_1024_CHARS` and the
  `MISSING_CHAR` for a comment glued to a quoted value (`"x"#c`), and reports undefined aliases nowhere.
  Expected syntax diagnostics come from yls's LSP output, never from the yaml package alone.
- 2026-12-01: the `line-index` crate breaks lines at `\n` only; yls (vscode TextDocument) also breaks at `\r\n`
  and a lone `\r`. oxyaml_syntax has its own `LineIndex`, tested against a port of the oracle's `offsetAt`/`positionAt`.
- 2026-12-01: the first "parity job fails on a regression" proof was red for the wrong reason (replay read the
  oracle version from `node_modules`, absent in CI). A failure proof counts only when the log shows the expected
  message (`REGRESSION …`), and a check that passes locally must also be run without local-only state.
- 2026-12-01: a base-vs-head benchmark compare that shares one target dir silently reused the base binary and reported
  "No change" for every run; only the deliberate-slowdown proof exposed it. Every regression guard gets a failure proof.
- 2026-12-01: yls's `convertAST` caches alias results per alias node, so a billion-laughs file converts in linear time
  (231 nodes for 9 levels × 10 aliases); only walking the result as a tree is exponential. Never recurse over `AstNode`
  children without a visited set or a depth limit where a document can hold aliases. Hostile aliases to one big anchor are
  quadratic in yls (93 s, 1.2 GB); oxyaml caps them (docs/DIFFERENCES.md #9).
- 2026-12-01: most corpus files end in a line break, so yls's parser gets no line counter for them (`isLastLineEmpty`) and the
  `toFixedOffsetLength` quirk never runs. A differential test of the AST must also run on copies with the trailing newline stripped.
- 2026-12-01: yls diagnostic quirks that parity needs (port in `oxyaml_ide::diagnostics`): error ranges run to the end of the
  start line *including* its line break (`TextBuffer.getLineLength`); an unused anchor whose parent is a flow sequence makes
  yls's validator throw (it iterates a token as an array), so the whole document and the ones after it get no diagnostics;
  with `&a &b x` it reports the first anchor; a whitespace-only file is parsed as `{<text>}` but positioned in the original.
- 2026-12-01: a parity percentage over a corpus that changed since recording counts files without an oracle result as
  failures; classify the report (`no oracle result`, schema-only, other) before reading the number.
- 2026-12-01: the CST build is instruction-bound (~190 Ir per input byte, about 1 IPC); moving it into an arena cut the whole
  parse 18% but left the CST time unchanged, and jemalloc was slower than glibc. Before a layout change, divide callgrind Ir by
  wall time: about 1 IPC means work, not memory. `perf` is blocked here (`perf_event_paranoid` = 4): use callgrind.
- 2026-12-01: `yaml/resultLimitReached` is debounced 2 s, so its parity result is timing-sensitive: a replay run while the machine
  builds can drop it (one false "regression" in symbols on set full). Re-run a lone limitReached mismatch on an idle machine before
  triaging it.
- 2026-12-01: the server's peak RSS on big.yaml was 903 MB while one parse peaks at 139 MB: glibc keeps one malloc arena per worker
  thread and none gives freed memory back. Measure memory once more with `MALLOC_ARENA_MAX=1` to split live data from allocator
  retention before optimising either. Also: requests on one document version must share one parse (open ran two side by side).
- 2026-12-01: CI parity failed with "Maximum call stack size exceeded" in the harness itself: yls answers selection ranges of an alias
  cycle (`&a [ 1, *a ]`) with 3 MB of nested JSON, and the recursive normalize passed locally at Node's default stack but not on the
  runner (fails locally at `--stack-size=700`). The harness now re-runs itself with a 4 MB stack. Test harness margins, not only results.
- 2026-12-02: cost audit mid-M2: empty Poll calls (each re-reads the whole chat), an Opus reviewer on code already equal to the
  oracle on 1,041 schemas, a 170-tool-call subagent and an 18 s corpus test inside every `cargo xtask ci` bought nothing. Rules
  now in "Token discipline"; chats split per task group. A corpus test that skips when its inputs are missing is a silent pass in
  CI: ignored corpus tests assert their inputs instead.
