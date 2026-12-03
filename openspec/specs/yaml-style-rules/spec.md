# yaml-style-rules Specification

## Purpose

Optional style checks yaml-language-server offers: forbidding flow collections and enforcing key order.

## Requirements

### Requirement: Flow style
When `yaml.style.flowMapping` or `yaml.style.flowSequence` is `forbid` the server SHALL report each flow mapping or sequence like the oracle; with `allow` (default) it SHALL report nothing.

#### Scenario: Default allows flow
- **WHEN** a file uses `{a: 1}` and settings are default
- **THEN** no style diagnostic is published

#### Scenario: Forbidden
- **WHEN** `yaml.style.flowMapping` is `forbid`
- **THEN** the flow mapping gets the oracle's diagnostic

### Requirement: Key ordering
When `yaml.keyOrdering` is true the server SHALL report keys that are not in alphabetical order as the oracle does.

#### Scenario: Unordered keys
- **WHEN** `yaml.keyOrdering` is true and `b` comes before `a`
- **THEN** the oracle's key-ordering diagnostic is published
