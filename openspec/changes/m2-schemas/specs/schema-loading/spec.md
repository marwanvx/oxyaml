## Purpose
Fetching and preparing schemas quickly and reliably, online and offline, with every JSON Schema reference resolved.

## ADDED Requirements

### Requirement: Sources and formats
The server SHALL load schemas from http(s) URLs, file URLs and paths, in JSON or YAML, and resolve `$ref`, `$id`, `$anchor` and `$dynamicRef` across documents.

#### Scenario: YAML schema file
- **WHEN** a modeline points to `schema.yaml`
- **THEN** the schema is parsed from YAML and applied

#### Scenario: Remote ref
- **WHEN** a schema `$ref`s another URL
- **THEN** the referenced schema is fetched once and used

### Requirement: Cache and offline
The server SHALL cache downloaded schemas on disk, revalidate them with HTTP caching headers, and SHALL work with cached or bundled catalog data when the network is unavailable.

#### Scenario: Offline start
- **WHEN** the machine has no network and the catalog was cached before
- **THEN** catalog associations still apply

#### Scenario: Unreachable schema
- **WHEN** a schema URL cannot be fetched and is not cached
- **THEN** a diagnostic with the oracle's message for an unloadable schema is published

### Requirement: Proxy
The server SHALL route schema downloads through `http.proxy` and honour `http.proxyStrictSSL`.

#### Scenario: Proxy set
- **WHEN** `http.proxy` is `http://proxy:3128`
- **THEN** schema requests go through the proxy

