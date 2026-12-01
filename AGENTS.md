# oxyaml: rules for agents

oxyaml is a fast YAML language server written in Rust. It is a drop-in replacement for
redhat-developer/yaml-language-server (`yls`, pinned in `tools/oracle/package.json`): same
`--stdio` command, same `yaml.*` settings, same modelines, same diagnostics and messages,
5–100× faster, a fraction of the memory, no Node.js.

Read in this order at the start of every session: this file → `STATUS.md` → `docs/PLAN.md` →
`openspec list` → the active change in `openspec/changes/<name>/`.

## Commands
| What | Command |
|---|---|
| Build / test | `cargo build`, `cargo test --workspace` |
| Lint (CI runs these) | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets` (CI sets `RUSTFLAGS=-D warnings`) |
| Release build for numbers | `cargo build --release` (profile `profiling` for flame graphs) |
| Parity vs oracle | `node tools/parity/run.mjs` (built in M0) |
| Benchmarks | see `tools/bench/README.md` |
| Specs | `npx @fission-ai/openspec@latest list` / `validate --strict` / `archive <change>` (set `OPENSPEC_TELEMETRY=0`) |

## How work is done (spec-driven, three lanes)
- **Tiny** (typo, one-line fix): fix + test, no spec.
- **Lite** (bug fix or internal change, no behaviour change): test first, fix, refactor, no spec change.
- **Full** (new or changed behaviour): an OpenSpec change. Milestones M0–M5 already exist as
  changes in `openspec/changes/`. Work them in order with the `openspec-apply-change` skill,
  tick tasks in `tasks.md` as they pass, then `openspec archive` so `openspec/specs/` always
  describes what is built. A new idea gets its own change (`openspec-propose`).

Each task: **red → green → refactor**. The refactor step is not optional: before moving on, look
for duplicated helpers, stringly-typed values and missing domain types across the whole crate.

## The oracle decides
Correct behaviour = what the pinned `yls` does. The parity harness (`tools/parity`) sends the
same LSP requests to both servers over the corpus and diffs the results. A feature is done when
its parity category meets the target in `docs/PLAN.md` and no other category regressed.
Intentional differences (bugs we fix, faster defaults) are listed in `docs/DIFFERENCES.md` with
a test each. Never "fix" a parity diff by changing the oracle's recorded output.

## Domain concepts (one home each, never re-invent)
Byte offsets are `TextSize`/`TextRange`; LSP positions are converted only at the server edge
through one `LineIndex` (UTF-16 aware). Documents are identified by `Url`, never by `String`
paths. Schema identity is `SchemaId` (a normalized URL). JSON pointers / key paths are one type.
Settings are one struct mirroring `yaml.*`. The full list lives in `docs/ARCHITECTURE.md`;
add new concepts there before using them in two places.

## Code rules
- No `unsafe`. No `async` in request handlers (the server is thread-based like ruff/rust-analyzer).
- No panics on user input: every parser and validator path must survive arbitrary bytes
  (a fuzz target per input-facing crate from M1).
- Errors: `thiserror` in libraries, `anyhow` only in the binary.
- Snapshot tests with `insta`; no trivial tests that restate a struct.
- New dependency: check it is maintained (recent release, real downloads) and say why in the change's design.md.
- Every number in README/STATUS must come with the command that produced it.
- Commit messages and PR descriptions: no Co-Authored-By or "Generated with" lines, no AI attribution of any kind.
- Git identity is set per repo: `marwanvx` with the GitHub noreply email.

## Agents and cost
The orchestrating agent (Opus) plans, reviews and integrates. Implementation tasks that are
fully specified go to Sonnet subagents (`model: sonnet`) with a self-contained brief: task id,
spec section, files, done-criteria, commands. Review every subagent result in a fresh context
against the spec and the parity numbers before ticking the task. Report token use per milestone
in STATUS.md.

## Lessons (append the same day you learn one)
- 2026-12-01: `rlsp-yaml` (Rust) is fast but missed a plain schema type error and reported
  180 false style warnings on a valid file. Speed without parity is worthless; parity first.
