# Proposal

## Why
Formatting and quick fixes complete feature parity with yls, and a command-line checker lets the
same engine run in CI and pre-commit (a second audience: teams validating Kubernetes, workflows and
compose files in pipelines).

## What Changes
- `textDocument/formatting` with `yaml.format.*` settings, Prettier-compatible output like yls.
- `textDocument/onTypeFormatting` on newline.
- Code actions yls offers (quick fixes for diagnostics, convert flow↔block, etc.) and code lens.
- `oxyaml check [paths]`: validate files with the same association and diagnostics; text, JSON and SARIF output.

## Capabilities
### New Capabilities
- `formatting`
- `code-actions`
- `cli-check`

### Modified Capabilities
None.

## Impact
oxyaml_ide, oxyaml binary; parity categories formatting, on-type, code-actions, code-lens. Budget: CLI throughput (docs/PLAN.md). Out of scope: packaging (M5).
