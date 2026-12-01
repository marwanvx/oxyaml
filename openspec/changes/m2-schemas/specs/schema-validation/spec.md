## Purpose
Reporting, as the user types, every place where a YAML document breaks its schemas, with exactly the diagnostics yaml-language-server reports.

## ADDED Requirements

### Requirement: Draft support
The server SHALL validate against draft-04, draft-07, 2019-09 and 2020-12 schemas, selecting the draft from `$schema` like the oracle.

#### Scenario: 2020-12 keywords
- **WHEN** a schema uses `prefixItems` and `unevaluatedProperties`
- **THEN** violations are reported as in the oracle

### Requirement: Same diagnostics as the oracle
For each schema problem the server SHALL publish range, message, severity, code and source equal to the oracle, including the oracle's choice of which alternative to report for `oneOf`/`anyOf`.

#### Scenario: Wrong type
- **WHEN** `replicas: "bad"` under a Deployment schema
- **THEN** the diagnostic message is `Incorrect type. Expected one of integer, null.` on the value range

#### Scenario: Additional property
- **WHEN** a key not allowed by `additionalProperties: false` is present
- **THEN** the oracle's additional-property diagnostic is published on the key

### Requirement: Disable additional properties
When `yaml.disableAdditionalProperties` is true the server SHALL treat every object schema as if `additionalProperties` were false.

#### Scenario: Extra key flagged
- **WHEN** the setting is true and a file has an unknown key
- **THEN** an additional-property diagnostic is published

### Requirement: Validation toggle
When `yaml.validate` is false the server SHALL publish no schema or syntax diagnostics.

#### Scenario: Validation off
- **WHEN** `yaml.validate` is false
- **THEN** `publishDiagnostics` carries an empty list for every open document

