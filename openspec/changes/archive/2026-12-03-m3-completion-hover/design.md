# Design

## Context
See proposal.md. yls: services/yamlCompletion.ts (1.8 k lines), yamlHover.ts, yamlDefinition.ts, yamlRename.ts, yamlLinks.ts.
Completion and hover consume `SchemaMatch` (a port of yls `getMatchingSchemas`, baseValidator.js), added in task 2.1.

## Goals / Non-Goals
**Goals:** identical item lists and hover markdown; latency budgets. **Non-Goals:** new completion ideas beyond yls
(they go in later changes and docs/DIFFERENCES.md).

## Decisions
1. **Port yamlCompletion.ts structure function by function** (context detection → collect from matching schemas →
   build insert text), then refactor behind parity. Its edge cases (empty lines, partial keys, flow context,
   array item dashes) are where behaviour lives.
2. **Insert text uses LSP snippets** only when the client advertises `snippetSupport`, like yls.
3. **Parity sampling:** per file, deterministic positions (PRNG seeded by the path, as `selection`): every key start, value start and
   empty line, capped at 20 per file; inputs are set all, set full and the schemastore test files with their schemas (the
   `schema-diagnostics` inputs), since completion and hover need a schema to say anything.
4. **Order:** the parity categories first (task 1.1), then `SchemaMatch` + hover (smaller, exercises the match), then completion
   split in two agents (keys, values) to stay under ~1 k translated JS lines each; anchors and links are independent.

## Risks / Trade-offs
- [Sort order differences] → the completion gate compares label, kind, insertText, filterText and sortText (docs/PLAN.md).
