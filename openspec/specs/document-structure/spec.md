# document-structure Specification

## Purpose

Giving editors the outline, folding regions and expand-selection ranges of a YAML file, matching yaml-language-server.

## Requirements

### Requirement: Document symbols
The server SHALL return hierarchical document symbols (or flat symbol information when the client lacks hierarchical support) with names, kinds and ranges equal to the oracle, limited to `yaml.maxItemsComputed`.

#### Scenario: Nested outline
- **WHEN** a Deployment manifest is opened
- **THEN** the symbol tree equals the oracle's for the same file

#### Scenario: Limit reached
- **WHEN** a file has more mapping entries than `yaml.maxItemsComputed`
- **THEN** the result is truncated at the limit like the oracle
- **AND** the server sends the `yaml/resultLimitReached` notification with the oracle's message

### Requirement: Folding ranges
The server SHALL return folding ranges for multi-line mappings, sequences, block scalars and comment blocks equal to the oracle, limited to `yaml.maxItemsComputed` like the oracle (which never applies the client's `rangeLimit` because the setting always has a value, and ignores `lineFoldingOnly`).

#### Scenario: Limit applies to folding
- **WHEN** `yaml.maxItemsComputed` is 5 and a file has more than 5 foldable regions
- **THEN** the first 5 ranges of the oracle's result are returned, whatever `rangeLimit` the client sent

#### Scenario: Fold a sequence
- **WHEN** a multi-line sequence spans lines 4–9
- **THEN** a folding range starting at line 4 is returned as in the oracle

### Requirement: Selection ranges
The server SHALL return nested selection ranges from the innermost token to the whole document for each requested position, equal to the oracle.

#### Scenario: Expand from a value
- **WHEN** a selection range is requested inside a scalar value
- **THEN** the chain goes value → key/value pair → parent mapping → document as in the oracle
