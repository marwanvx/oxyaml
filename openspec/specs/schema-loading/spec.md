# schema-loading Specification

## Purpose

Fetching and preparing schemas quickly and reliably, online and offline, with every JSON Schema reference resolved.

## Requirements

### Requirement: Sources and formats
The server SHALL load schemas from http(s) URLs, file URLs and paths, in JSON or YAML, and resolve `$ref`, `$id`, `$anchor` and `$dynamicRef` across documents.

#### Scenario: YAML schema file
- **WHEN** a modeline points to `schema.yaml`
- **THEN** the schema is parsed from YAML and applied

#### Scenario: Remote ref
- **WHEN** a schema `$ref`s another URL
- **THEN** the referenced schema is fetched once and used

### Requirement: Cache and offline
The server SHALL cache downloaded schemas and the catalog on disk, fetch them fresh when the network is available, and SHALL use the cached copies when it is not.

#### Scenario: Offline start
- **WHEN** the machine has no network and the catalog was cached before
- **THEN** catalog associations still apply

#### Scenario: Unreachable schema
- **WHEN** a schema URL cannot be fetched and is not cached
- **THEN** a diagnostic with the oracle's message for an unloadable schema is published

### Requirement: Proxy
The server SHALL route schema downloads through `http.proxy`, honour `http.proxyStrictSSL`, and trust the operating system's certificate store.

#### Scenario: Proxy set
- **WHEN** `http.proxy` is `http://proxy:3128`
- **THEN** schema requests go through the proxy

#### Scenario: TLS-inspecting proxy
- **WHEN** the proxy re-signs TLS with a root certificate installed in the operating system's store
- **THEN** schema downloads succeed

### Requirement: Re-validation on schema change
The server SHALL re-validate every open document that uses a schema when that schema finishes downloading, and when a local schema file it uses changes (`workspace/didChangeWatchedFiles`).

#### Scenario: Schema arrives after open
- **WHEN** a document is opened before its remote schema has downloaded
- **THEN** diagnostics are published again once the schema arrives

#### Scenario: Local schema edited
- **WHEN** a local schema file used by an open document changes on disk
- **THEN** the document is re-validated against the new schema

### Requirement: Untrusted schema input
The server SHALL never crash or hang on any schema content and SHALL report an unloadable schema instead.

#### Scenario: Garbage schema
- **WHEN** a schema URL returns random bytes
- **THEN** the oracle's unloadable-schema diagnostic is published and the server keeps serving
