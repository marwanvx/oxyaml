# Design

## Context
See proposal.md. yls formats through Prettier's YAML printer (services/yamlFormatter.ts) and on-type through
yamlOnTypeFormatting.ts; code actions in yamlCodeActions.ts, lens in yamlCodeLens.ts.

## Goals / Non-Goals
**Goals:** byte-identical formatting for the corpus; a CLI that shares the engine. **Non-Goals:** our own style choices.

## Decisions
1. **Formatter:** first measure `pretty_yaml` 0.6 (Prettier-style, used by dprint and malva) against Prettier output
   on the corpus; adopt if ≥ 95% identical and patch the rest; otherwise write a printer over our tree.
   Alternative: Biome's YAML formatter (100% Prettier-compatible, but its crates are unstable to depend on).
2. **CLI:** `clap` 4, `ignore` (gitignore-aware walking), `rayon` for parallel checks, `serde-sarif` for SARIF 2.1.0.
3. **CLI config:** `.oxyaml.toml` with the same keys as `yaml.*` (schemas, customTags, kubernetesVersion, …).

## Risks / Trade-offs
- [Prettier YAML quirks] → keep a fixture per quirk; list deliberate deviations in docs/DIFFERENCES.md.
