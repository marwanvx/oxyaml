# yaml-syntax-diagnostics Specification

## Purpose

Telling the user, as they type, where a YAML file is not valid YAML, with the same ranges and messages as yaml-language-server.

## Requirements

### Requirement: Syntax errors reported
The server SHALL publish a diagnostic for every YAML syntax error in every document of a file, with range, message, severity and source equal to the oracle.

#### Scenario: Bad indentation
- **WHEN** a mapping value is indented inconsistently
- **THEN** one error diagnostic is published with the same range and message as the oracle

#### Scenario: Second document broken
- **WHEN** the second of three `---` separated documents has an unclosed flow sequence
- **THEN** the error is reported in the second document and the other documents are still processed

### Requirement: Diagnostics follow the document
The server SHALL report diagnostic ranges in the negotiated position encoding, SHALL clear a document's diagnostics when it is closed, and SHALL never publish diagnostics computed for an older version after a newer one.

#### Scenario: Emoji before an error
- **WHEN** a line contains an emoji before a syntax error
- **THEN** the reported range starts at the same character as the oracle reports

#### Scenario: Close clears diagnostics
- **WHEN** a client closes a document that has diagnostics
- **THEN** an empty `publishDiagnostics` is sent for it

#### Scenario: Stale result dropped
- **WHEN** two edits arrive while diagnostics for the first are still running
- **THEN** only diagnostics for the second version are published

### Requirement: Anchor hints
The server SHALL report unused anchors and unresolved aliases as the oracle does (information severity, unnecessary tag, same message and range).

#### Scenario: Unused anchor
- **WHEN** a file defines `&base` and never uses `*base`
- **THEN** one information diagnostic `Unused anchor "&base"` is published at the anchor

### Requirement: Suppression comments
The server SHALL drop a diagnostic whose line is preceded by a `# yaml-language-server-disable` comment, for all messages or only those containing one of the listed substrings, as the oracle does.

#### Scenario: Disabled line
- **WHEN** `# yaml-language-server-disable` precedes a line with a syntax error
- **THEN** no diagnostic is published for that line

### Requirement: Validation toggle
When `yaml.validate` is false the server SHALL publish no diagnostics for any document: no syntax diagnostics, and no schema diagnostics once schemas are supported.

#### Scenario: Validation off at start
- **WHEN** `yaml.validate` is false and a broken file is opened
- **THEN** `publishDiagnostics` carries an empty list

#### Scenario: Validation turned off
- **WHEN** the client changes `yaml.validate` to false while documents with diagnostics are open
- **THEN** each open document gets an empty `publishDiagnostics`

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
The server SHALL accept tags listed in `yaml.customTags` (forms `!Tag`, `!Tag kind`, `!Tag kind:returnType`) and report unknown tags as the oracle does.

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
- **THEN** the server answers later requests and publishes diagnostics for the file
