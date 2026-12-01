## Purpose
Choosing the JSON Schemas that apply to each YAML document from every source yaml-language-server supports, in the same priority order.

## ADDED Requirements

### Requirement: Settings globs
The server SHALL associate schemas from `yaml.schemas`, where keys are schema URLs, paths or the keyword `kubernetes` and values are glob patterns or lists of them, matched against the document path as the oracle matches them.

#### Scenario: Glob match
- **WHEN** `yaml.schemas` maps `./ci.schema.json` to `.ci/*.yml`
- **THEN** documents under `.ci/` are validated against that schema

#### Scenario: Kubernetes keyword
- **WHEN** `yaml.schemas` maps `kubernetes` to `k8s/**` and `yaml.kubernetesVersion` is `1.33.0`
- **THEN** k8s files use the 1.33.0 schema URL the oracle builds

### Requirement: Modelines and inline schema
The server SHALL honour `# yaml-language-server: $schema=<url>`, `# $schema: <url>` and a top-level `$schema` property, resolving relative paths from the document's directory.

#### Scenario: Modeline wins
- **WHEN** a file has a modeline and also matches a settings glob
- **THEN** the modeline schema is used as in the oracle

#### Scenario: Relative path
- **WHEN** a modeline names `../schemas/app.json`
- **THEN** the path is resolved from the YAML file's directory

### Requirement: Catalog and Kubernetes detection
The server SHALL use the SchemaStore catalog from `yaml.schemaStore.url` when `yaml.schemaStore.enable` is true, and SHALL pick CRD schemas from `yaml.kubernetesCRDStore.url` by `apiVersion` and `kind` when enabled.

#### Scenario: Workflow file
- **WHEN** `.github/workflows/ci.yml` is opened with default settings
- **THEN** the GitHub workflow schema from the catalog is applied

#### Scenario: Custom resource
- **WHEN** a Kubernetes file declares `apiVersion: cert-manager.io/v1` and `kind: Certificate`
- **THEN** the CRD store schema for that group, kind and version is applied

### Requirement: Detection can be disabled
The server SHALL skip settings, catalog and CRD detection for files matching `yaml.disableSchemaDetection` while still honouring modelines.

#### Scenario: Disabled but modeline present
- **WHEN** a file matches the disable pattern and has a modeline
- **THEN** only the modeline schema is applied

### Requirement: Client-provided associations
The server SHALL accept `json/schemaAssociations` notifications and answer custom schema provider requests exactly as the oracle does.

#### Scenario: Association notification
- **WHEN** the client sends `json/schemaAssociations` for `*.foo.yaml`
- **THEN** matching documents are re-validated against the given schema

