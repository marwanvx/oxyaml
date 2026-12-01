# Design

## Context
See proposal.md. yls's validator lives in src/languageservice/parser/schemaValidation (base + per-draft, 2.2 k lines TS)
and its association logic in services/yamlSchemaService.ts (2.2 k lines) and utils (modeline, k8s, CRD, globs).

## Goals / Non-Goals
**Goals:** identical diagnostics; schemas compiled once and shared; network never blocks the main loop.
**Non-Goals:** completion and hover (M3), though the validator must expose "matching schemas per node" for them.

## Decisions
1. **Port the yls validator logic instead of using a generic validator.** Messages, ranges and the best-match choice
   for oneOf/anyOf are yls-specific; the same matching machinery feeds completion and hover in M3.
   `jsonschema` 0.64 is used only in tests as a cross-check of valid/invalid verdicts on the SchemaStore corpus.
2. **References:** evaluate `referencing` 0.64 for `$ref`/`$id`/`$dynamicRef` resolution; if its API cannot give us
   resolved subschemas with source locations, resolve in oxyaml_schema directly.
3. **Compile once:** `Schema` is an arena of compiled nodes keyed by `SchemaId`, shared as `Arc`; validation walks the
   YAML tree once per document version.
4. **I/O:** `ureq` 3 (blocking, small, rustls) on a dedicated fetch thread; results come back as local tasks that
   re-validate affected documents. Cache dir via `etcetera`/`dirs`; ETag/Last-Modified revalidation.
   Alternative: reqwest (pulls tokio; not needed).
5. **Globs:** `globset` with the oracle's matching rules (pattern relative to workspace, `**`, negation); parity tests cover dotfolders.
6. **Bundled snapshot:** SchemaStore catalog JSON embedded at build time (`include_bytes!`), refreshed by a release task.

## Risks / Trade-offs
- [oneOf/anyOf best-match differences] → port the scoring code path literally, then refactor behind parity.
- [Large schemas (Kubernetes all.json) memory] → compile lazily per reachable subschema; measure RSS on bench big.
