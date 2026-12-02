# Tasks

## 1. Oracle and schema model
- [x] 1.1 `schema-diagnostics` parity category (design Decision 2) and recordings of yls on set full; the CI parity job also replays it (restores the corpus cache); verify `node tools/parity/run.mjs --set full --category schema-diagnostics --record` records every SchemaStore test file without a harness error.
- [x] 1.2 Harvest yls's schema tests (`schemaValidation`, `schema`, `yamlSchemaService` test files: schema, YAML input, expected diagnostics) into fixtures; verify the harvest script's count is recorded in its header and the fixtures are committed.
- [x] 1.3 `SchemaId`, `Schema`/`SchemaRef` arena from JSON and YAML text, `SchemaLoader` trait; port of yls's `resolveSchemaContent` (`$ref`, `$id`, `$anchor`, `$dynamicRef`, unresolvable-ref errors); verify `cargo test -p oxyaml_schema` parses and resolves every corpus SchemaStore schema without panic and the harvested resolution cases pass.
- [x] 1.4 Refactor check (one URL normalization, no string schema ids); verify `cargo xtask ci`.

## 2. Validation
- [x] 2.1 Port `baseValidator.js` and the draft-04/07/2019-09/2020-12 validators with yls messages, oneOf/anyOf best-match and problem ranges, JS-regex translation (Decision 5); verify the harvested validation fixtures pass (`cargo test -p oxyaml_schema`).
- [x] 2.2 Wire validation into diagnostics: `yaml.schemas` globs (picomatch port, Decision 6) to local files and `vscode/content`, schema problems merged as `yamlValidation.js` does; verify the schema-diagnostics parity category meets the M2 gate in docs/PLAN.md on set full.
- [x] 2.3 `yaml.disableAdditionalProperties`, the unloadable-schema diagnostic, the invalid-schema diagnostic (only the meta-schema checks the harvested yls cases need, no general meta-validator), the `yaml.validate` toggle for schema diagnostics; verify scenario tests.
- [x] 2.4 Refactor check across oxyaml_schema; verify `cargo xtask ci`.

## 3. Association
- [x] 3.2 SchemaStore catalog, CRD store by apiVersion/kind, `json/schemaAssociations`; verify scenario tests.
- [ ] 3.2b `schemaSequence` (schema per document index, `finalizeResolvedSchema`; 3 harvested fixtures skip it); verify those fixtures equal the oracle.
- [x] 3.1 Settings globs in full (`kubernetes` keyword and version, relative paths, multi-root workspace folders), modelines per YAML document, inline `$schema`, priority order, `disableSchemaDetection`; verify the diagnostics category reaches 100% on set all and the harvested association tests pass.
- [x] 3.2 SchemaStore catalog, CRD store by apiVersion/kind, `json/schemaAssociations`, `schemaSequence` (schema per document index, `finalizeResolvedSchema`; 3 harvested fixtures skip it); verify scenario tests.
- [ ] 3.3 Custom protocol: `yaml/get/jsonSchema`, `yaml/get/all/jsonSchemas`, `yaml/supportSchemaSelection` + `yaml/schema/store/initialized`, `yaml/registerCustomSchemaRequest` + `custom/schema/request` + `custom/schema/content`, `json/schema/modify`; verify a schema-protocol parity category equal to the oracle.
- [ ] 3.4 Refactor check across oxyaml_resolver; verify `cargo xtask ci`.

## 4. Network loading
- [x] 4.1 Fetch thread, proxy and OS trust store, disk cache (fetch fresh, fall back to the cached copy when the fetch fails); verify integration tests with a local HTTP server.
- [ ] 4.2 Re-validate open documents when a fetched schema arrives and when a watched local schema file changes; verify the schema-loading scenario tests.
- [ ] 4.3 Fuzz target `fuzz_schema` in the scheduled CI job; verify 1 hour without crash (command in STATUS.md).
- [ ] 4.4 Refactor check; verify `cargo xtask ci`.

## 5. Style rules
- [ ] 5.1 flowMapping/flowSequence/keyOrdering; verify parity on yls fixtures.

## 6. Status
- [ ] 6.1 Bench with schemas (open→diag, edit→diag, RSS); verify STATUS.md updated with numbers from `node tools/bench/drive.mjs`.
- [ ] 6.2 Parity per category and token use; verify STATUS.md updated with numbers from `node tools/parity/run.mjs`.
