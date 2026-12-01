> Draft — re-plan at milestone start against the archived specs and the M0 parser decision.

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
   `jsonschema` is used only in tests as a cross-check of valid/invalid verdicts on the SchemaStore corpus.
2. **References:** evaluate `referencing` for `$ref`/`$id`/`$dynamicRef` resolution; if its API cannot give us
   resolved subschemas with source locations, resolve in oxyaml_schema directly. Schemas named by a `$ref` are
   loaded through the `SchemaLoader` trait that oxyaml_schema defines and oxyaml_resolver implements, so
   oxyaml_schema stays free of I/O.
3. **Compile once:** `Schema` is an arena of compiled nodes keyed by `SchemaId`, shared as `Arc`; validation walks the
   YAML tree once per document version.
4. **I/O (oxyaml_resolver only):** `ureq` with the OS trust store on a dedicated fetch thread; results come back as
   local tasks that re-validate affected documents. Cache dir via `etcetera`; ETag/Last-Modified revalidation.
   Local schema files are watched through `workspace/didChangeWatchedFiles`. Versions and alternatives:
   docs/ARCHITECTURE.md "Dependencies".
5. **Fuzzing:** a `fuzz_schema` target feeds arbitrary bytes through schema parsing and compilation.
6. **Globs:** `globset` with the oracle's matching rules (pattern relative to workspace, `**`, negation); parity tests cover dotfolders.
7. **Bundled snapshot:** SchemaStore catalog JSON embedded at build time (`include_bytes!`), refreshed by
   `cargo xtask catalog` before each release (m5-release tasks).
8. **Custom protocol:** handlers follow yls 2.0.0 (`src/requestTypes.ts`, `languageserver/handlers/`); parity cases
   drive each message in a schema-protocol category.

## Risks / Trade-offs
- [oneOf/anyOf best-match differences] → port the scoring code path literally, then refactor behind parity.
- [Large schemas (Kubernetes all.json) memory] → compile lazily per reachable subschema; measure RSS on bench big.
