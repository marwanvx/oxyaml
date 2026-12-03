# code-actions Specification

## Purpose

Offering the same quick fixes and code lenses as yaml-language-server.

## Requirements

### Requirement: Quick fixes
For each diagnostic and selection the server SHALL return code actions with titles, kinds and edits equal to the oracle's.

#### Scenario: Fix suggestion
- **WHEN** a diagnostic has a fix in the oracle
- **THEN** the same titled action with the same edit is returned

### Requirement: Code lens
The server SHALL return code lenses equal to the oracle's, such as the schema link lens at the top of a document.

#### Scenario: Schema lens
- **WHEN** a document has an associated schema
- **THEN** a lens naming the schema is returned as in the oracle
