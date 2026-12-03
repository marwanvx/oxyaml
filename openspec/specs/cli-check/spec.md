# cli-check Specification

## Purpose

Running the same YAML and schema checks from the command line, for CI and pre-commit.

## Requirements

### Requirement: Check files
`oxyaml check [PATH...]` SHALL validate the given files and directories (default: current directory, respecting .gitignore) with the same association and diagnostics as the server, reading settings from `.oxyaml.toml` or `--config`.

#### Scenario: Errors found
- **WHEN** a directory contains one invalid Deployment
- **THEN** the command prints the problem with file:line:column and exits with code 1

#### Scenario: All valid
- **WHEN** every file is valid
- **THEN** the command prints a summary and exits with code 0

### Requirement: Machine output
The command SHALL support `--format text|json|sarif`. JSON output SHALL be an array of `{"path", "diagnostics"}` objects in sorted path order using server diagnostic JSON; SARIF 2.1.0 output SHALL be accepted by GitHub code scanning.

#### Scenario: JSON
- **WHEN** `--format json` is used
- **THEN** stdout is a JSON array of `{"path", "diagnostics"}` objects for every checked file (relative `/` path inside cwd) with `diagnostics` matching `textDocument/publishDiagnostics`

#### Scenario: SARIF
- **WHEN** `--format sarif` is used
- **THEN** stdout validates against SARIF 2.1.0 (`utf16CodeUnits`, `%SRCROOT%` in `originalUriBaseIds`, 1-based `region`, `<source>/<code>` `ruleId`, `level`, `message.text`, `tool.driver`)

### Requirement: Fast batch
The command SHALL check files in parallel and reuse compiled schemas across files.

#### Scenario: Large repo
- **WHEN** 10,000 YAML files are checked with cached schemas
- **THEN** the run meets the `oxyaml check` budget in docs/PLAN.md, measured against the parity harness collecting the oracle's diagnostics for the same files
