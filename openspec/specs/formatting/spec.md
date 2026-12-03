# formatting Specification

## Purpose

Formatting YAML documents and indenting on newline the way yaml-language-server does.

## Requirements

### Requirement: Document formatting
The server SHALL return edits whose result is equal to the oracle's, byte for byte, for the same input and `yaml.format.*` settings (singleQuote, bracketSpacing, proseWrap, printWidth, trailingComma), and none when `yaml.format.enable` is false.

#### Scenario: Format a file
- **WHEN** a messy compose file is formatted with default settings
- **THEN** the resulting text equals the oracle's result

#### Scenario: Disabled
- **WHEN** `yaml.format.enable` is false
- **THEN** formatting returns no edits

### Requirement: On-type formatting
On newline the server SHALL return the indentation edits the oracle returns for mappings and sequence items.

#### Scenario: After a key
- **WHEN** Enter is pressed after `spec:`
- **THEN** the new line is indented one level as in the oracle
