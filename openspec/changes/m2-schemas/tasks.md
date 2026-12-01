> Draft — re-plan at milestone start against the archived specs and the M0 parser decision.

# Tasks

## 1. Schema model and loading
- [ ] 1.1 `Schema`/`SchemaId` model for all four drafts, JSON and YAML sources; verify parsing every schema in SchemaStore src/schemas/json without error.
- [ ] 1.2 Reference resolution ($ref, $id, $anchor, $dynamicRef) through `SchemaLoader`; verify unit tests from the JSON-Schema-Test-Suite ref cases.
- [ ] 1.3 Fetch thread, disk cache with revalidation, proxy and OS trust store, offline catalog snapshot; verify integration tests with a local HTTP server.
- [ ] 1.4 Re-validate open documents when a fetched schema arrives and when a watched local schema file changes; verify the schema-loading scenario tests.
- [ ] 1.5 Fuzz target `fuzz_schema` in the scheduled CI job; verify 1 hour without crash (command in STATUS.md).
- [ ] 1.6 Refactor check (one URL normalization, no string schema ids); verify `cargo xtask ci`.

## 2. Association
- [ ] 2.1 Settings globs incl. `kubernetes` keyword and version, multi-root workspace folders; verify parity on yls schemaSelection/settings fixtures.
- [ ] 2.2 Modelines (per YAML document), inline `$schema`, priority order, disableSchemaDetection; verify scenario tests, including multi-document files.
- [ ] 2.3 SchemaStore catalog, CRD store by apiVersion/kind, `json/schemaAssociations`; verify scenario tests.
- [ ] 2.4 Custom protocol: `yaml/get/jsonSchema`, `yaml/get/all/jsonSchemas`, `yaml/supportSchemaSelection` + `yaml/schema/store/initialized`, `yaml/registerCustomSchemaRequest` + `custom/schema/request` + `custom/schema/content`, `yaml/registerContentRequest` + `vscode/content`, `json/schema/modify`; verify a schema-protocol parity category in tools/parity equal to the oracle.
- [ ] 2.5 Refactor check across oxyaml_resolver; verify `cargo xtask ci`.

## 3. Validation
- [ ] 3.1 Port base validator + draft04/07/2019/2020 with yls messages; verify JSON-Schema-Test-Suite verdicts agree with the `jsonschema` crate.
- [ ] 3.2 oneOf/anyOf best-match and problem ranges; verify the schema-diagnostics parity category meets its gate in docs/PLAN.md.
- [ ] 3.3 disableAdditionalProperties and the unloadable-schema diagnostic; extend the `yaml.validate` toggle test to schema diagnostics; verify scenario tests.
- [ ] 3.4 Expose `SchemaMatch` (applicable subschemas per node) for M3; verify unit tests.
- [ ] 3.5 Refactor check across oxyaml_schema; verify `cargo xtask ci`.

## 4. Style rules
- [ ] 4.1 flowMapping/flowSequence/keyOrdering; verify parity on yls fixtures.

## 5. Status
- [ ] 5.1 Bench with schemas (open→diag, edit→diag, RSS); verify STATUS.md updated with numbers from `node tools/bench/drive.mjs`.
- [ ] 5.2 Parity per category and token use; verify STATUS.md updated with numbers from `node tools/parity/run.mjs`.
