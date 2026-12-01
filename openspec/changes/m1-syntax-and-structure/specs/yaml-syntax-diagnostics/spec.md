## Purpose
Telling the user, as they type, where a YAML file is not valid YAML, with the same ranges and messages as yaml-language-server.

## ADDED Requirements

### Requirement: Syntax errors reported
The server SHALL publish a diagnostic for every YAML syntax error in every document of a file, with range, message, severity and source equal to the oracle.

#### Scenario: Bad indentation
- **WHEN** a mapping value is indented inconsistently
- **THEN** one error diagnostic is published with the same range and message as the oracle

#### Scenario: Second document broken
- **WHEN** the second of three `---` separated documents has an unclosed flow sequence
- **THEN** the error is reported in the second document and the other documents are still processed

### Requirement: Valid files are quiet
The server SHALL publish an empty diagnostics list for syntactically valid YAML when no schema applies.

#### Scenario: Clean file
- **WHEN** a valid Kubernetes manifest is opened with no schema association
- **THEN** `publishDiagnostics` carries an empty list

### Requirement: YAML version setting
The server SHALL parse with YAML 1.2 by default and with YAML 1.1 rules when `yaml.yamlVersion` is `1.1`, including the scalar resolution differences (yes/no/on/off, octal, sexagesimal).

#### Scenario: 1.1 booleans
- **WHEN** `yaml.yamlVersion` is `1.1` and a value is `yes`
- **THEN** the value resolves to boolean true for later schema validation

#### Scenario: 1.2 default
- **WHEN** no version is set and a value is `yes`
- **THEN** the value resolves to the string `yes`

### Requirement: Custom tags
The server SHALL accept tags listed in `yaml.customTags` (forms `!Tag`, `!Tag kind`, `!Tag kind:returnType`) and report unknown tags exactly as the oracle does.

#### Scenario: CloudFormation tag
- **WHEN** `yaml.customTags` contains `!Ref scalar` and a file uses `!Ref MyBucket`
- **THEN** no diagnostic is published for the tag

#### Scenario: Unlisted tag
- **WHEN** a file uses `!GetAtt` and it is not listed
- **THEN** the oracle's unresolved-tag diagnostic is published

### Requirement: Robust parsing
The server SHALL never crash or hang on any input bytes and SHALL keep serving other documents.

#### Scenario: Garbage input
- **WHEN** a 1 MB file of random bytes is opened
- **THEN** the server answers later requests and reports diagnostics within the budget

