# Contributing to oxyaml

oxyaml is a Rust drop-in replacement for
[yaml-language-server](https://github.com/redhat-developer/yaml-language-server). Its behaviour is
defined by that server (the oracle).

## Setup
- Rust: installed automatically by rustup from `rust-toolchain.toml`.
- Node.js (only for the oracle, parity harness and benchmarks): `npm ci --prefix tools/oracle`.
- Before every PR: `cargo xtask ci` (the same checks CI runs). Other commands: [AGENTS.md](AGENTS.md#commands).

## Kinds of change
- **Small fix** (typo, one-line bug fix): a pull request with a test.
- **Bug fix or internal change** without a behaviour change: write the failing test first, then the fix.
- **New or changed behaviour**: open an issue first. Show what yaml-language-server does (its source or
  its LSP output) and what oxyaml should do; intentional differences go in
  [docs/DIFFERENCES.md](docs/DIFFERENCES.md) with a test.

Each change: **red → green → refactor**. Before moving on, look for duplicated helpers,
stringly-typed values and missing domain types across the crate.

## The oracle decides
Correct behaviour is what the pinned yaml-language-server does. The parity harness
(`tools/parity`) sends the same LSP requests to both servers over the corpus and diffs the results.
"Equal to the oracle" in a spec means equal except the differences listed in
[docs/DIFFERENCES.md](docs/DIFFERENCES.md), each with a test. A change must not lower any parity
category (`node tools/parity/run.mjs --set all --replay --check -- target/release/oxyaml --stdio`). Never
"fix" a parity diff by changing the oracle's recorded output.

## Code rules
- No `unsafe`. No `async` in request handlers (the server is thread-based).
- No panics on user input: every parser and validator path survives arbitrary bytes (fuzz targets
  in `fuzz/`). A panic that still happens is caught per request (see docs/ARCHITECTURE.md).
- Errors: `thiserror` in libraries, `anyhow` only in the binary.
- Comments: only the why the code cannot show, one line where possible. A port names its yls/eemeli source once in the
  item's doc comment. No restating the code, no history, no notes for the reviewer (those go in the report).
- Snapshot tests with `insta`; no trivial tests that restate a struct.
- Domain concepts and dependencies have one home: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
  Add a concept there before using it in two places. A new dependency must be maintained (recent
  release, real downloads) and gets a row in the Dependencies table (version, why, alternative).
- Every number in the README or [docs/benchmarks.md](docs/benchmarks.md) comes with the command that produced it.

## Commits and pull requests
- [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:`, …), one task per commit.
- A PR names the issue it fixes and the parity or benchmark numbers it moved.
- Security issues: see [SECURITY.md](SECURITY.md). Conduct: [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
