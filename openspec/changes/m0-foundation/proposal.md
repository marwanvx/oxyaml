# Proposal

## Why
Every later milestone is judged by parity with yaml-language-server (yls) and by speed. Without the
oracle harness, corpus and benchmarks in place first, agents would build features that look right
but drift from yls. The server also needs its lifecycle and text sync before any feature can be observed.

## What Changes
- CI on Linux, macOS and Windows through one command, `cargo xtask ci` (fmt, clippy with warnings denied, tests).
- `tools/oracle`: pinned yls with a lockfile. `tools/corpus`: committed manifest with pinned commits,
  a committed smoke set, and `cargo xtask corpus` to fetch the full data.
- `tools/parity`: differential LSP harness that drives yls and oxyaml with identical requests and
  reports parity per category. Replay mode compares oxyaml against recorded oracle output, so CI needs
  Node but not yls; `tools/parity/baseline.json` holds the numbers regressions are checked against.
- Parser bake-off with numbers; the chosen parser recorded in this design.
- `oxyaml` / `oxyaml --stdio`: launch flags, initialize / initialized / shutdown / exit, capability
  negotiation, document open/change/close with incremental sync, cancellation, panic isolation,
  settings intake, logging.

## Capabilities
### New Capabilities
- `server-lifecycle`: launch, handshake, capabilities, settings intake, cancellation, panic isolation, shutdown.
- `document-sync`: open/change/close with full and incremental sync and correct positions.

### Modified Capabilities
None.

## Impact
First code in oxyaml_settings, oxyaml_syntax (`LineIndex`), oxyaml_server and the oxyaml binary; xtask tasks;
dev tooling under tools/; CI. Parity category introduced: lifecycle (sync is checked by tests of the
server's document text). Budgets: the startup number is recorded in STATUS.md (budgets bind at M5,
docs/PLAN.md).

Out of scope: any YAML or schema feature (M1+).
