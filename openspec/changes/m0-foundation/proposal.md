# Proposal

## Why
Every later milestone is judged by parity with yaml-language-server (yls) and by speed. Without the
oracle harness, corpus and benchmarks in place first, agents would build features that look right
but drift from yls (the failure seen in rlsp-yaml). The server also needs its lifecycle and text
sync before any feature can be observed.

## What Changes
- CI on Linux/macOS/Windows: fmt, clippy (deny warnings), tests.
- `tools/oracle`: pinned yls; `tools/corpus`: fetch script + manifest for the test corpus.
- `tools/parity`: differential LSP harness that drives yls and oxyaml with identical requests and
  reports parity per category; recorded oracle results are cached so CI does not need Node for every run.
- `tools/bench` wired into CI as a regression guard (relative, not absolute).
- Parser bake-off with numbers; the chosen parser recorded in this design.
- `oxyaml --stdio`: initialize / initialized / shutdown / exit, capability negotiation, document
  open/change/close with incremental sync, cancellation, settings intake.

## Capabilities
### New Capabilities
- `server-lifecycle`: start, handshake, capabilities, settings intake, shutdown.
- `document-sync`: open/change/close with full and incremental sync and correct UTF-16 positions.

### Modified Capabilities
None.

## Impact
New crates' first code (oxyaml_server, oxyaml binary). New dev tooling under tools/. CI workflow.
Parity categories introduced: lifecycle, sync. Budgets introduced: startup.

Out of scope: any YAML or schema feature (M1+).
