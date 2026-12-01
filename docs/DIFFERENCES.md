# Intentional differences from yaml-language-server

Each entry: what differs, why, the test that pins it. Parity counts exclude these.
"test:" names the planned test until it exists.

| # | Area | yls behaviour | oxyaml behaviour | Why | Test |
|---|---|---|---|---|---|
| 1 | Position encoding | UTF-16 only | selects UTF-8 when the client offers it in `general.positionEncodings`, else UTF-16 | no conversion cost for clients that can take bytes | test: `document_sync::utf8_negotiated` (M0 5.4) |
| 2 | Diagnostics model | push only (`publishDiagnostics`) | pull (`textDocument/diagnostic`) when the client supports it, else push | client controls timing; no wasted work on hidden files | test: `diagnostics::pull_when_supported` (M1 2.2) |
| 3 | `serverInfo` | name `yaml-language-server` and its version | name `oxyaml` and the binary version | identifies the server | test: `server_lifecycle::server_info` (M0 5.1) |
| 4 | Capabilities | all yls providers | only providers built so far; reaches yls's set at M4 | never advertise what is not implemented | test: `server_lifecycle::capabilities_per_milestone` (M0 5.1) |
| 5 | Launch flags | `--node-ipc`, `--socket=`, `--pipe=` select a transport | these exit with code 2 and a clear message; other unknown flags are ignored; stdio is the default | stdio is what every editor uses; a client waiting on another transport would hang | test: `server_lifecycle::launch_flags` (M0 5.1) |
