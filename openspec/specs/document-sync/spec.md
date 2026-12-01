# document-sync Specification

## Purpose

Keeping the server's copy of each open YAML document identical to the editor's, including incremental edits and position encodings, which every later feature depends on.

## Requirements

### Requirement: Open, change and close
The server SHALL track documents through `didOpen`, `didChange` and `didClose`, advertise incremental sync, and accept full-content changes too.

#### Scenario: Incremental edits applied
- **WHEN** a client sends three range edits to an open document
- **THEN** the server's text equals the client's text byte for byte

#### Scenario: Full content change
- **WHEN** a client sends a change without a range
- **THEN** the server's text is replaced by the sent text

#### Scenario: Close forgets the text
- **WHEN** a client closes a document
- **THEN** the server no longer holds its text

### Requirement: Position encoding
The server SHALL interpret positions in UTF-16 code units unless the client offers `utf-8` in `general.positionEncodings`, in which case it SHALL select UTF-8 and use byte columns.

#### Scenario: Edit after an emoji
- **WHEN** a range edit starts after an emoji on the same line and UTF-16 is in use
- **THEN** the server's text equals the client's text byte for byte

#### Scenario: UTF-8 negotiated
- **WHEN** the client offers `utf-8` position encoding
- **THEN** the initialize result selects `utf-8` and later range edits are applied by byte column

### Requirement: Version ordering
The server SHALL ignore changes whose version is lower than the document's current version.

#### Scenario: Stale change ignored
- **WHEN** a change arrives with a version lower than the current one
- **THEN** the server's text is unchanged
