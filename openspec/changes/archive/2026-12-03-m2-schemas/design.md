# Design

## Context
See proposal.md. yls 2.0.0 (the oracle, compiled JS in `tools/oracle/node_modules/yaml-language-server/out/src`) has its own
validator, not vscode-json-languageservice's: `languageservice/parser/schemaValidation/` (`baseValidator.js` 1.3 k lines,
`draft04/07/2019/2020Validator.js`, `validatorFactory.js`). Association and `$ref` resolution live in
`languageservice/services/yamlSchemaService.js` (1.6 k lines), with `utils/schemaUrls.js`, `utils/paths.js`,
`services/modelineUtil.js`, `services/k8sSchemaUtil.js`, `services/schemaRequestHandler.js` and
`languageserver/handlers/settingsHandlers.js`. Diagnostics are assembled in `services/yamlValidation.js`.
SchemaStore schemas by draft (corpus, 1,022 with `$schema`): draft-07 929, 2020-12 84, 2019-09 5, draft-04 4.

## Goals / Non-Goals
**Goals:** diagnostics equal to the oracle's; each schema loaded and resolved once and shared; network never blocks the main loop.
**Non-Goals:** completion and hover (M3), including the per-node schema matches they need (built in M3), and a general
meta-schema validator (yls's AJV check is ported only as far as its own test cases need).

## Decisions
1. **Translate yls, file by file.** The validator, `$ref` resolution, association priority, modelines, URL helpers and
   the Kubernetes/CRD logic are ports of the files above, keeping their function names in doc comments so a diff against
   yls stays readable. No generic validator and no `referencing`/`jsonschema`: yls's messages, ranges, oneOf/anyOf
   best-match and unresolved-`$ref` handling are its own, and a cross-check against the spec would only report yls's
   deviations. Unit tests are harvested from yls's `test/schemaValidation.test.ts`, `test/schema.test.ts` and
   `test/yamlSchemaService.test.ts` (inputs and expected diagnostics), as `tools/corpus/harvest-yls-tests.mjs` did for YAML.
2. **Oracle first: a `schema-diagnostics` parity category** (task 1.1) before any validator code. Inputs: the SchemaStore
   test and negative-test YAML files in the corpus (`src/test/<name>/`, `src/negative_test/<name>/`), each associated
   through `yaml.schemas` with its local `src/schemas/json/<name>.json`. `https://json.schemastore.org/<x>.json` references
   are served offline from the same directory through `yaml/registerContentRequest` + `vscode/content`, so recordings are
   deterministic and need no network. This set is the M2 exit gate's "corpus". The `diagnostics` category (modeline and
   `$schema` files of set all) must reach 100% too.
3. **Schema model:** a resolved schema is an arena of nodes (`Schema`, nodes addressed by `SchemaRef`) built once per
   `SchemaId` from JSON or YAML text; keywords are parsed into typed fields, `$ref` becomes a `SchemaRef` (cycles are
   plain indices). Shared as `Arc<Schema>`. Loading a referenced document goes through the `SchemaLoader` trait
   (oxyaml_schema, no I/O) implemented by oxyaml_resolver.
4. **Validation input:** the validator walks the M1 AST (`oxyaml_syntax::ast`, a port of yls's ASTNode), so node
   offsets and JS value semantics are already yls's.
5. **Regular expressions:** `pattern`, `patternProperties` and `format` regexes are JavaScript regexes; translate the
   JS-only syntax yls relies on and match with `fancy-regex` (lookaround and backreferences, which SchemaStore schemas use).
   A pattern that does not compile is handled as yls handles an invalid `new RegExp`.
6. **Globs:** yls matches `fileMatch` with picomatch (`**/` prefix, `!` negation, `dot: false`); globset cannot express
   the dotfile rule, so oxyaml_resolver ports the picomatch subset to a regex. Parity tests cover dotfolders.
7. **I/O (oxyaml_resolver only):** files first (task 2.2); network later (group 4): `ureq` with the OS trust store on a
   fetch thread, results come back as tasks that re-validate affected documents; disk cache via `etcetera`: every
   load fetches fresh and writes the cache, a failed fetch falls back to the cached copy (yls keeps no disk cache, so
   no conditional requests and no bundled catalog). Local schema files are watched through
   `workspace/didChangeWatchedFiles`.
8. **Custom protocol:** handlers follow yls 2.0.0 (`requestTypes.js`, `languageserver/handlers/`); a `schema-protocol`
   parity category drives each message.
9. **Fuzzing:** a `fuzz_schema` target feeds arbitrary bytes through schema parsing, resolution and validation.

## Risks / Trade-offs
- [oneOf/anyOf best-match differences] → port the scoring code path literally, then refactor behind parity.
- [JS vs Rust regex semantics] → patterns that differ are found by the parity category; translate or list in DIFFERENCES.md.
- [Large schemas (Kubernetes) memory] → resolve once per `SchemaId`, share; measure RSS on bench big (task 6.1).
