# Design

## Context
See proposal.md. Re-planned 2026-12-03 against `openspec/specs/` and the M4 numbers in STATUS.md. Parity is 100% in every
recorded category; what is left is speed, memory, distribution and launch. Patterns to copy: ruff and ty (cargo-dist
releases, VS Code extension bundling platform binaries). Versions: docs/ARCHITECTURE.md "Dependencies".

Gap to each budget (docs/PLAN.md), from STATUS.md:

| Metric | small: now / budget | big: now / budget |
|---|---|---|
| startup | 3.1–3.4 / 10 ms (met) | 2.4–2.6 / 10 ms (met) |
| parse only | — | 144–150 / 20 ms |
| open → diagnostics, schema cached | 591–646 / 15 ms (cold compile of the 665 KB Kubernetes schema) | 1,135–1,159 / 250 ms |
| edit → diagnostics | 10.2–10.3 / 10 ms | 462–468 / 60 ms |
| completion / hover | met | met |
| peak RSS | 24.6 / 20 MB | 867–913 / 150 MB |
| `oxyaml check` vs harness | 16× / 50× | |

## Goals / Non-Goals
**Goals:** every budget met as a release gate; one-step install everywhere; reproducible benchmark claims.
**Non-Goals:** paid code signing before income; changing a budget (only the owner can, with numbers in hand).

## Decisions
1. **Gate measurement.** `tools/bench/drive.mjs` stays the one client. "Schema cached" means compiled in the running server:
   the gate opens the file once, closes it, and times the second open (a cold-open number is still recorded in STATUS.md).
   Each metric is the median of 5 runs; a gate script compares the JSON with the PLAN.md table and exits non-zero naming
   the metric. The gate runs on `ubuntu-latest` (PLAN.md platform) in a `bench-gate` workflow (manual and on release tags).
2. **Profiling:** callgrind (perf is blocked on the owner's machine), Ir ÷ wall near 1 IPC means instruction work.
3. **Schema speed:** compiled schemas are kept per `SchemaId` and content hash and survive settings rebuilds and document
   closes; validation results are cached per YAML document (text hash + schema), so an edit re-validates only the changed
   document of a multi-document file. Cold compile is profiled separately (Kubernetes, the five Kestra schemas).
4. **CLI throughput:** `oxyaml check` uses the disk cache for remote schemas when fresh (yls's LSP behaviour is unchanged)
   and shares compiled schemas across worker threads; then find the serial wait (5 s wall vs 7.5 s CPU on 6 threads).
5. **Parse:** 7× is needed. Profile first; the work is fewer instructions in `Parser::step`/`next`, `token_type` and the
   lexer's line slicing (`wip/m1-1.7-parse-perf` targets compose). Checkpoint after the profile: if the budget needs a change
   beyond the eemeli/yaml port's structure, stop and report the numbers to the owner before any rewrite.
6. **Memory:** first shrink the tree and AST (~100 bytes per input byte), then choose the allocator by measurement
   (glibc with one arena, jemalloc, mimalloc: STATUS.md numbers); the choice must keep latency budgets.
7. **Merging:** `cargo xtask done` pushes a branch and opens a PR with auto-merge; protection then also binds admins.
8. **cargo-dist** (`dist` profile) for binaries, installers (shell, powershell, npm, homebrew), sha256 checksums and
   GitHub artifact attestations from one config; targets from the distribution spec.
9. **PyPI** via maturin with `bindings = "bin"` (as ruff does) for uvx and pre-commit users.
10. **VS Code:** platform-specific VSIX per target with the binary inside; contributes the same `yaml.*` settings as
    redhat.vscode-yaml. On activation, if redhat.vscode-yaml is enabled, it does not start a server and offers to disable
    Red Hat's extension for the workspace. Marketplace and Open VSX. Its CI job runs only when `editors/` changes.
11. **Zed:** extension that downloads the matching GitHub release binary. **Claude Code plugin** registering `oxyaml --stdio`.
12. **winget** manifest generated from the release.
13. **crates.io:** keep `publish = false` for 1.0 (decided in 6.5). Publishing the binary needs all seven workspace crates published
    under reserved names and a semver promise for library crates nobody else uses; Rust users install with the shell installer or
    `cargo install --locked --git https://github.com/marwanvx/oxyaml oxyaml`. Revisit after launch if users ask for `cargo install oxyaml`.
    Verified by `cargo publish --dry-run -p oxyaml` failing with "`oxyaml` cannot be published".

## Risks / Trade-offs
- [Parse 20 ms may be out of reach for a faithful port] → Decision 5 checkpoint; never weaken the budget silently.
- [Validation cache returns stale results] → key on text hash, schema hash and settings generation; parity replay after the change.
- [Windows Defender flags new binaries] → publish via Marketplace VSIX and winget; consider SignPath free OSS signing.
