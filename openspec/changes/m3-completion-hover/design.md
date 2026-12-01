> Draft — re-plan at milestone start against the archived specs and the M0 parser decision.

# Design

## Context
See proposal.md. yls: services/yamlCompletion.ts (1.8 k lines), yamlHover.ts, yamlDefinition.ts, yamlRename.ts, yamlLinks.ts.
Completion and hover consume `SchemaMatch` from M2.

## Goals / Non-Goals
**Goals:** identical item lists and hover markdown; latency budgets. **Non-Goals:** new completion ideas beyond yls
(they go in later changes and docs/DIFFERENCES.md).

## Decisions
1. **Port yamlCompletion.ts structure function by function** (context detection → collect from matching schemas →
   build insert text), then refactor behind parity. Its edge cases (empty lines, partial keys, flow context,
   array item dashes) are where behaviour lives.
2. **Insert text uses LSP snippets** only when the client advertises `snippetSupport`, like yls.
3. **Parity sampling:** completion requested at every key start, every value start and every empty line of each
   corpus file (deterministic cap per file) so results are stable.

## Risks / Trade-offs
- [Sort order differences] → the completion gate compares label, kind, insertText, filterText and sortText (docs/PLAN.md).
