# Proposal

## Why
Schema validation is the reason people install the Red Hat YAML extension (Kubernetes, GitHub
Actions, compose, OpenAPI via SchemaStore) and the part where yls is slowest and uses the most memory.
It must match yls exactly, including which error is reported for oneOf/anyOf.

## What Changes
- Schema association from all yls sources with yls priority: `yaml.schemas` globs (including the
  `kubernetes` keyword and `yaml.kubernetesVersion`), modelines (both formats), inline `$schema`,
  `json/schemaAssociations`, custom schema provider requests, SchemaStore catalog, Kubernetes CRD store;
  `yaml.disableSchemaDetection`; multi-root workspaces.
- The yls custom protocol: schema selection requests, custom schema and content requests, schema
  modification, store-initialized notification.
- Schema loading: http(s), file, relative paths, JSON and YAML schema files; `http.proxy`,
  `http.proxyStrictSSL`; disk cache with revalidation; offline start with a bundled catalog snapshot; re-validation when a fetched schema arrives or a
  local schema file changes; a fuzz target for schema parsing (untrusted remote input).
- Validation for draft-04, draft-07, 2019-09, 2020-12 with yls messages; `yaml.disableAdditionalProperties`.
- Style rules: `yaml.style.flowMapping`, `yaml.style.flowSequence`, `yaml.keyOrdering`.

## Capabilities
### New Capabilities
- `schema-association`: deciding which schemas apply to a document.
- `schema-loading`: fetching, parsing, caching and resolving schemas.
- `schema-validation`: reporting where a document breaks its schemas.
- `yaml-style-rules`: optional style diagnostics.

### Modified Capabilities
None.

## Impact
oxyaml_schema, oxyaml_resolver, oxyaml_ide; parity categories schema-diagnostics and schema-protocol;
budgets open→diag, edit→diag with schemas and memory (numbers recorded, gates at M5: docs/PLAN.md). Out of scope: completion and hover (M3).
