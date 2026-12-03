# Contributing to oxyaml

oxyaml is a Rust drop-in replacement for
[yaml-language-server](https://github.com/redhat-developer/yaml-language-server). Its behaviour is
defined by that server (the oracle) and by the specs in `openspec/`.

## Setup
- Rust: installed automatically by rustup from `rust-toolchain.toml`.
- Node.js (only for the oracle, parity harness and benchmarks): `npm ci --prefix tools/oracle`.
- Before every PR: `cargo xtask ci` (the same checks CI runs). Other commands: [AGENTS.md](AGENTS.md#commands).

## Three lanes
- **Tiny** (typo, one-line fix): fix + test, no spec.
- **Lite** (bug fix or internal change, no behaviour change): test first, fix, refactor, no spec change.
- **Full** (new or changed behaviour): an OpenSpec change in `openspec/changes/` (proposal, specs,
  design, tasks), reviewed before code.

Each task: **red → green → refactor**. Before moving on, look for duplicated helpers,
stringly-typed values and missing domain types across the crate.

## The oracle decides
Correct behaviour is what the pinned yaml-language-server does. The parity harness
(`tools/parity`) sends the same LSP requests to both servers over the corpus and diffs the results.
"Equal to the oracle" in a spec means equal except the differences listed in
[docs/DIFFERENCES.md](docs/DIFFERENCES.md), each with a test. A feature is done when its parity
category meets its gate in [docs/PLAN.md](docs/PLAN.md) and no other category regressed. Never
"fix" a parity diff by changing the oracle's recorded output.

## Code rules
- No `unsafe`. No `async` in request handlers (the server is thread-based).
- No panics on user input: every parser and validator path survives arbitrary bytes (fuzz targets
  from M1). A panic that still happens is caught per request (see docs/ARCHITECTURE.md).
- Errors: `thiserror` in libraries, `anyhow` only in the binary.
- Comments: only the why the code cannot show, one line where possible. A port names its yls/eemeli source once in the
  item's doc comment. No restating the code, no history, no notes for the reviewer (those go in the report).
- Snapshot tests with `insta`; no trivial tests that restate a struct.
- Domain concepts and dependencies have one home: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
  Add a concept there before using it in two places. A new dependency must be maintained (recent
  release, real downloads) and gets a row in the Dependencies table (version, why, alternative).
- Every number in README or STATUS comes with the command that produced it.

## Commits and pull requests
- [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:`, …), one task per commit.
- A PR names the OpenSpec change and task it implements, and the parity or bench numbers it moved.
- `cargo xtask done` commits on the current task branch and opens or reuses a PR to `main` with auto-merge. Starting
  on `main` creates `task/<change>-<task-id>` and returns to `main` after the commit and PR step. Pull after the PR
  merges. Use `--no-push` to keep the commit local.
- Security issues: see [SECURITY.md](SECURITY.md). Conduct: [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
