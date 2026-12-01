## Purpose
Starting, initializing, configuring and stopping the oxyaml language server the same way editors start yaml-language-server today, so oxyaml can replace it by changing only the command.

## ADDED Requirements

### Requirement: Drop-in launch command
The server SHALL speak LSP over stdin/stdout when started as `oxyaml`, `oxyaml --stdio` or `oxyaml server`, and SHALL ignore unknown yls launch flags with a warning on stderr instead of exiting.

#### Scenario: Launched like yls
- **WHEN** an editor starts `oxyaml --stdio` and sends `initialize`
- **THEN** the server answers with an `InitializeResult` within 10 ms
- **AND** `serverInfo.name` is `oxyaml` and `serverInfo.version` is the binary version

#### Scenario: Unknown flag
- **WHEN** the editor passes `--node-ipc`
- **THEN** the server logs a warning on stderr and still serves LSP on stdio

### Requirement: Capability negotiation
The server SHALL advertise only capabilities it implements in the current build, using the same trigger characters and option shapes as the pinned yls for the ones it implements.

#### Scenario: Only built features advertised
- **WHEN** a client initializes oxyaml built at milestone M0
- **THEN** the result advertises text document sync and no completion, hover or formatting provider

#### Scenario: Same shape as yls
- **WHEN** a client initializes both servers after M3
- **THEN** the completion provider trigger characters are equal in both results

### Requirement: Settings intake
The server SHALL accept settings under the `yaml`, `http`, `[yaml]` and `editor` sections through `initializationOptions`, `workspace/didChangeConfiguration` and `workspace/configuration` pulls, with yls default values for anything not provided.

#### Scenario: Pulled configuration
- **WHEN** the client supports `workspace/configuration`
- **THEN** the server requests the `yaml`, `http`, `[yaml]` and `editor` sections after `initialized`
- **AND** missing keys take the yls defaults

#### Scenario: Pushed change
- **WHEN** the client sends `didChangeConfiguration` with `yaml.validate: false`
- **THEN** open documents are re-evaluated and their diagnostics are cleared

### Requirement: Orderly shutdown
The server SHALL answer `shutdown` with null, reject later requests with `InvalidRequest`, and exit with code 0 on `exit` after `shutdown` or code 1 on `exit` without it.

#### Scenario: Normal stop
- **WHEN** the client sends `shutdown` then `exit`
- **THEN** the process exits with code 0

#### Scenario: Exit without shutdown
- **WHEN** the client sends `exit` first
- **THEN** the process exits with code 1

### Requirement: Request cancellation
The server SHALL honour `$/cancelRequest` for requests that have not completed by answering them with `RequestCancelled`, and SHALL drop pending work for superseded document versions.

#### Scenario: Cancelled hover
- **WHEN** a hover request is cancelled before it completes
- **THEN** its response carries error code `RequestCancelled` (-32800)

