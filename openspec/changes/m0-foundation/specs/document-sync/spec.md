## Purpose
Keeping the server's copy of each open YAML document identical to the editor's, including incremental edits and UTF-16 positions, which every later feature depends on.

## ADDED Requirements

### Requirement: Open, change and close
The server SHALL track documents through `didOpen`, `didChange` and `didClose`, advertise incremental sync, and accept full-content changes too.

#### Scenario: Incremental edits applied
- **WHEN** a client sends three range edits to an open document
- **THEN** the server text equals the client text byte for byte

#### Scenario: Close forgets state
- **WHEN** a client closes a document
- **THEN** its diagnostics are cleared with an empty `publishDiagnostics`

### Requirement: UTF-16 positions
The server SHALL interpret and produce positions in UTF-16 code units unless the client negotiates UTF-8 through `general.positionEncodings`.

#### Scenario: Emoji before an error
- **WHEN** a line contains an emoji before a syntax error
- **THEN** the reported range starts at the same character as the oracle reports

#### Scenario: UTF-8 negotiated
- **WHEN** the client offers `utf-8` position encoding
- **THEN** the server selects it and uses byte columns

### Requirement: Version ordering
The server SHALL ignore changes whose version is lower than the current version and SHALL never publish diagnostics computed for an older version after a newer one.

#### Scenario: Stale result dropped
- **WHEN** two edits arrive while diagnostics for the first are still running
- **THEN** only diagnostics for the second version are published

