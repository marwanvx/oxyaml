# schema-association Specification

## Purpose

Choosing the JSON Schemas that apply to each YAML document from every source yaml-language-server supports, in the same priority order.

## Requirements

### Requirement: Settings globs
The server SHALL associate schemas from `yaml.schemas`, where keys are schema URLs, paths or the keyword `kubernetes` and values are glob patterns or lists of them, matched against the document path as the oracle matches them.

#### Scenario: Glob match
- **WHEN** `yaml.schemas` maps `./ci.schema.json` to `.ci/*.yml`
- **THEN** documents under `.ci/` are validated against that schema

#### Scenario: Kubernetes keyword
- **WHEN** `yaml.schemas` maps `kubernetes` to `k8s/**` and `yaml.kubernetesVersion` is `1.33.0`
- **THEN** k8s files use the 1.33.0 schema URL the oracle builds

### Requirement: Modelines and inline schema
The server SHALL honour `# yaml-language-server: $schema=<url>`, `# $schema: <url>` and a top-level `$schema` property, resolving relative paths from the document's directory. In a multi-document file a modeline SHALL apply only to the YAML document whose header comments contain it.

#### Scenario: Modeline wins
- **WHEN** a file has a modeline and also matches a settings glob
- **THEN** the modeline schema is used as in the oracle

#### Scenario: Relative path
- **WHEN** a modeline names `../schemas/app.json`
- **THEN** the path is resolved from the YAML file's directory

#### Scenario: Modeline in a multi-document file
- **WHEN** a file has two `---` separated documents and only the second one's header comments contain a modeline
- **THEN** the modeline schema applies to the second document only, as in the oracle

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
The server SHALL accept `json/schemaAssociations` notifications and apply them as the oracle does.

#### Scenario: Association notification
- **WHEN** the client sends `json/schemaAssociations` for `*.foo.yaml`
- **THEN** matching documents are re-validated against the given schema

### Requirement: Workspace folders
The server SHALL support multi-root workspaces (`workspaceFolders` in `initialize` and `workspace/didChangeWorkspaceFolders`) and resolve relative schema paths and globs against the workspace folders as the oracle does.

#### Scenario: Two roots
- **WHEN** a workspace has two folders and `yaml.schemas` maps a relative schema path to `*.yml`
- **THEN** documents in each folder get the schema resolved as in the oracle

### Requirement: Schema selection requests
The server SHALL answer `yaml/get/jsonSchema` with the schemas applied to the given document and `yaml/get/all/jsonSchemas` with those plus every known schema (fields `uri`, `name`, `description`, `versions`, `usedForCurrentFile`, `fromStore`), equal to the oracle. After the client sends `yaml/supportSchemaSelection`, the server SHALL send `yaml/schema/store/initialized` once its schema settings are applied.

#### Scenario: Status-bar schema picker
- **WHEN** the client requests `yaml/get/all/jsonSchemas` for an open workflow file
- **THEN** the result is equal to the oracle's, with the workflow schema marked `usedForCurrentFile`

#### Scenario: Store initialized
- **WHEN** the client has sent `yaml/supportSchemaSelection` and settings are applied
- **THEN** the server sends `yaml/schema/store/initialized`

### Requirement: Client schema providers
After `yaml/registerCustomSchemaRequest` the server SHALL ask the client for a document's schemas with `custom/schema/request`. It SHALL load schema URIs with a scheme other than file or http(s) through `custom/schema/content`, and after `yaml/registerContentRequest` SHALL load http(s) schemas through `vscode/content`. It SHALL apply `json/schema/modify` requests (add, delete, deleteAll) to schema content as the oracle does.

#### Scenario: Custom schema provider
- **WHEN** the client registered a custom schema request and answers `custom/schema/request` with `foo://bar`
- **THEN** the server fetches the schema with `custom/schema/content` and validates the document against it

#### Scenario: Content through the client
- **WHEN** the client sent `yaml/registerContentRequest` and a schema URL is https
- **THEN** the server requests it with `vscode/content` instead of downloading it
