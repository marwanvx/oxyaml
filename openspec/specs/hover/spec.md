# hover Specification

## Purpose

Showing what a YAML key or value means, taken from its schema, the same way yaml-language-server does.

## Requirements

### Requirement: Schema documentation
On hover over a key or value the server SHALL return markdown equal to the oracle's: title, description or markdownDescription, enum value descriptions, examples, and the schema source line when `yaml.hoverSchemaSource` is true.

#### Scenario: Describe a key
- **WHEN** the cursor is on `replicas` in a Deployment
- **THEN** the hover markdown equals the oracle's

### Requirement: Anchor hover
When `yaml.hoverAnchor` is true, hovering an alias SHALL show the anchored content as the oracle does.

#### Scenario: Alias hover
- **WHEN** the cursor is on `*defaults`
- **THEN** the hover shows the content of `&defaults`

### Requirement: Hover toggle
When `yaml.hover` is false the server SHALL return null for hover requests.

#### Scenario: Hover off
- **WHEN** `yaml.hover` is false
- **THEN** hover returns null
