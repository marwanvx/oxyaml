# anchors Specification

## Purpose

Go to definition, rename and hover for YAML anchors and their aliases, matching yaml-language-server.

## Requirements

### Requirement: Go to anchor
Go to definition on an alias SHALL return the location of its anchor in the same document, as the oracle does.

#### Scenario: Definition
- **WHEN** definition is requested on `*base`
- **THEN** the location of `&base` is returned

### Requirement: Rename anchor
Rename on an anchor or alias SHALL return a workspace edit renaming the anchor and all its aliases in that document, and SHALL reject invalid anchor names like the oracle.

#### Scenario: Rename
- **WHEN** rename `base` to `common` is requested on `&base`
- **THEN** the edit changes the anchor and every `*base` alias
