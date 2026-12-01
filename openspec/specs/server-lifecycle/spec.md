# server-lifecycle Specification

## Purpose

Starting, initializing, configuring and stopping the oxyaml language server the same way editors start yaml-language-server today, so oxyaml can replace it by changing only the command.

## Requirements

### Requirement: Drop-in launch command
The server SHALL speak LSP over stdin/stdout when started as `oxyaml` or `oxyaml --stdio`. It SHALL exit with code 2 and a message on stderr naming the flag when started with `--node-ipc`, `--socket=<port>` or `--pipe=<name>`, and SHALL ignore any other unknown flag.

#### Scenario: Launched like yls
- **WHEN** an editor starts `oxyaml --stdio` and sends `initialize`
- **THEN** the server answers with an `InitializeResult`
- **AND** `serverInfo.name` is `oxyaml` and `serverInfo.version` is the binary version

#### Scenario: Unsupported transport
- **WHEN** the editor passes `--node-ipc`
- **THEN** the process exits with code 2 and stderr says that only stdio is supported

#### Scenario: Unknown flag
- **WHEN** the editor passes `--some-flag`
- **THEN** the server ignores it and serves LSP on stdio

### Requirement: Capability negotiation
The server SHALL advertise only capabilities it implements in the current build, with the same trigger characters and option shapes as the oracle for the ones it implements, so that the initialize result is equal to the oracle's.

#### Scenario: Only built features advertised
- **WHEN** a client initializes oxyaml built at milestone M0
- **THEN** the result advertises text document sync and no completion, hover or formatting provider

#### Scenario: Same result as the oracle
- **WHEN** a client sends the same `initialize` request to both servers
- **THEN** the results are equal to the oracle's

### Requirement: Settings intake
The server SHALL accept settings under the `yaml`, `http`, `[yaml]` and `editor` sections through `initializationOptions`, `workspace/didChangeConfiguration` and `workspace/configuration` pulls, with yls default values for anything not provided.

#### Scenario: Pulled configuration
- **WHEN** the client supports `workspace/configuration`
- **THEN** the server requests the `yaml`, `http`, `[yaml]` and `editor` sections after `initialized`
- **AND** missing keys take the yls defaults

#### Scenario: Pushed change
- **WHEN** the client sends `didChangeConfiguration`
- **THEN** the server pulls the four sections again, or uses the pushed values when the client does not support pulls

### Requirement: Orderly shutdown
The server SHALL answer `shutdown` with null, reject later requests with `InvalidRequest`, and exit with code 0 on `exit` after `shutdown` or code 1 on `exit` without it.

#### Scenario: Normal stop
- **WHEN** the client sends `shutdown` then `exit`
- **THEN** the process exits with code 0

#### Scenario: Exit without shutdown
- **WHEN** the client sends `exit` first
- **THEN** the process exits with code 1

### Requirement: Request cancellation
The server SHALL answer requests cancelled with `$/cancelRequest` before they complete with `RequestCancelled`, and SHALL drop pending work for superseded document versions.

#### Scenario: Cancelled request
- **WHEN** `$/cancelRequest` arrives for a request that has not completed
- **THEN** its response carries error code `RequestCancelled` (-32800)

### Requirement: Panic isolation
The server SHALL catch a panic in any request or notification handler, log it, answer the request with `InternalError` (-32603), and keep serving.

#### Scenario: Handler panics
- **WHEN** a request handler panics
- **THEN** that request gets an `InternalError` response
- **AND** the next request is answered normally

### Requirement: Logging
The server SHALL write its log to stderr and `window/logMessage`, at the level set by the `OXYAML_LOG` environment variable.

#### Scenario: Debug level
- **WHEN** the server starts with `OXYAML_LOG=debug`
- **THEN** debug messages appear on stderr
