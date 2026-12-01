> Draft — re-plan at milestone start against the archived specs and the M0 parser decision.

# Design

## Context
See proposal.md. yls formats through Prettier's YAML printer (services/yamlFormatter.ts) and on-type through
yamlOnTypeFormatting.ts; code actions in yamlCodeActions.ts, lens in yamlCodeLens.ts.

## Goals / Non-Goals
**Goals:** formatting equal to the oracle's on the corpus (gate: docs/PLAN.md); a CLI that shares the engine. **Non-Goals:** our own style choices.

## Decisions
1. **Formatter:** first measure `pretty_yaml` (Prettier-style, used by dprint and malva) against Prettier output
   on the corpus; adopt it if patching it can reach the formatting gate in docs/PLAN.md; otherwise write a printer
   over our tree.
   Alternative: Biome's YAML formatter (100% Prettier-compatible, but its crates are unstable to depend on).
2. **CLI:** `clap`, `ignore` (gitignore-aware walking), `rayon` for parallel checks; SARIF 2.1.0 through `serde-sarif` or
   hand-written types, decided here. Positions come from `LineIndex` (oxyaml_syntax). Versions: docs/ARCHITECTURE.md.
3. **CLI config:** `.oxyaml.toml` with the same keys as `yaml.*` (schemas, customTags, kubernetesVersion, …), parsed by
   oxyaml_settings into the same `Settings` the server uses.

## Risks / Trade-offs
- [Prettier YAML quirks] → keep a fixture per quirk; list deliberate deviations in docs/DIFFERENCES.md.
