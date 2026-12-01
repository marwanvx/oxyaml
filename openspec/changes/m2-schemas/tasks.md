# Tasks

## 1. Schema model and loading
- [ ] 1.1 `Schema`/`SchemaId` model for all four drafts, JSON and YAML sources; verify parsing every schema in SchemaStore src/schemas/json without error.
- [ ] 1.2 Reference resolution ($ref, $id, $anchor, $dynamicRef); verify unit tests from the JSON-Schema-Test-Suite ref cases.
- [ ] 1.3 Fetch thread, disk cache with revalidation, proxy, offline catalog snapshot; verify integration tests with a local HTTP server.
- [ ] 1.4 Refactor check (one URL normalization, no string schema ids).

## 2. Association
- [ ] 2.1 Settings globs incl. `kubernetes` keyword and version; verify parity on yls schemaSelection/settings fixtures.
- [ ] 2.2 Modelines, inline `$schema`, priority order, disableSchemaDetection; verify scenario tests.
- [ ] 2.3 SchemaStore catalog, CRD store by apiVersion/kind, json/schemaAssociations, custom schema provider; verify scenario tests.

## 3. Validation
- [ ] 3.1 Port base validator + draft04/07/2019/2020 with yls messages; verify JSON-Schema-Test-Suite verdicts agree with `jsonschema` crate.
- [ ] 3.2 oneOf/anyOf best-match and problem ranges; verify schema-diagnostics parity ≥ 99% on the corpus.
- [ ] 3.3 disableAdditionalProperties, validate toggle, unloadable-schema diagnostic; verify scenario tests.
- [ ] 3.4 Expose `SchemaMatch` (applicable subschemas per node) for M3; verify unit tests.
- [ ] 3.5 Refactor check across oxyaml_schema.

## 4. Style rules
- [ ] 4.1 flowMapping/flowSequence/keyOrdering; verify parity on yls fixtures.

## 5. Performance and status
- [ ] 5.1 Bench with schemas: open→diag and edit→diag within budgets, RSS ≤ 150 MB on big; verify numbers in STATUS.md.
- [ ] 5.2 STATUS.md parity per category and token use.

## Workflow follow-up
- Archive with `openspec archive m2-schemas` when the M2 exit gate is met.
