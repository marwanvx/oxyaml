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
| 6 | Settings at initialize | reads settings only from the `workspace/configuration` pull (`initializationOptions` is used for `l10nPath` only) | also applies `initializationOptions`, an object keyed by section name (`yaml`, `http`, `[yaml]`, `editor`), as the first settings | clients that cannot answer pulls, and settings known before the first pull | `settings_intake::initialization_options_provide_the_first_settings` (M0 5.3) |
| 7 | Push-only clients | on `didChangeConfiguration` and `initialized` always sends `workspace/configuration`, even when the client did not advertise it, and ignores `params.settings` | pulls only when the client advertises `workspace.configuration`; otherwise applies the pushed `params.settings` | a request the client cannot answer is wasted and the pushed values would be lost | `settings_intake::push_only_client_gets_no_request_and_uses_pushed_settings` (M0 5.3) |
| 8 | Version ordering | applies every `didChange` whatever its version | ignores a change whose version is lower than the open document's (an equal version is applied) | an out-of-order change would corrupt the text every feature reads | `document_sync::stale_change_ignored` (M0 5.4) |
