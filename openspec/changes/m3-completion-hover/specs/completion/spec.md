## Purpose
Suggesting keys, values and snippets while typing YAML, driven by the document's schemas, with the same items as yaml-language-server.

## ADDED Requirements

### Requirement: Schema-driven items
At any position the server SHALL return completion items whose labels, kinds, insert texts, filter texts and sort order equal the oracle's for the same document, schema and settings.

#### Scenario: Container keys
- **WHEN** the cursor is on an empty line inside `containers[0]` of a Deployment
- **THEN** the item labels equal the oracle's, including `image`, `ports` and `resources`

#### Scenario: Enum values
- **WHEN** the cursor is after `imagePullPolicy: `
- **THEN** the items are `Always`, `IfNotPresent`, `Never` as in the oracle

### Requirement: Defaults and snippets
The server SHALL offer schema `default`, `examples` and `defaultSnippets` and SHALL include non-required properties with defaults in inserted text unless `yaml.disableDefaultProperties` is true.

#### Scenario: Snippet offered
- **WHEN** a schema property has `defaultSnippets`
- **THEN** a snippet item with the snippet body is returned as in the oracle

### Requirement: Settings honoured
The server SHALL return no items when `yaml.completion` is false and SHALL indent inserted text using `[yaml].editor.tabSize`, falling back to `editor.tabSize`, then 2.

#### Scenario: Tab size 4
- **WHEN** `[yaml].editor.tabSize` is 4 and an object skeleton is inserted
- **THEN** nested lines are indented by 4 spaces

### Requirement: Fast completion
The server SHALL answer completion within 5 ms on a 500-line file and 30 ms on a 50,000-line file with a cached schema.

#### Scenario: Big file
- **WHEN** completion is requested in bench big.yaml
- **THEN** the response arrives within 30 ms

