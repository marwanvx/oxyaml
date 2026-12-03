# document-links Specification

## Purpose

Making schema references and URLs in YAML files clickable where yaml-language-server does.

## Requirements

### Requirement: Links
The server SHALL return document links equal to the oracle's for the same file.

#### Scenario: Modeline link
- **WHEN** a file has a schema modeline with a URL
- **THEN** a document link covering the URL is returned
