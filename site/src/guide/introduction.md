# Introduction

oxyaml is a YAML language server and command-line checker written in Rust. It implements the same editor settings and schema associations as yaml-language-server, the server behind Red Hat YAML. The native binary runs without Node.js.

## In your editor

Connect your editor to `oxyaml --stdio` for YAML diagnostics, schema-aware completion and hover, formatting, and navigation. The [VS Code extension](/docs/editors/vscode/) includes the binary. For a standalone binary and other editors, start with [Installation](/docs/installation/).

## On the command line

Run [`oxyaml check`](/docs/cli/) to validate files and directories with the same diagnostics engine. Use [`.oxyaml.toml`](/docs/cli/config/) to share schema and validation settings with your team.

If you already use Red Hat YAML, follow the [migration guide](/docs/migration/) and review the [intentional differences](/docs/differences/).
