# Quick start

## Check a file

[Install the binary](/docs/installation/), then run the checker from your project directory.

```sh
oxyaml check .github/workflows
```

You can also pass a single file or run `oxyaml check` to check the current directory. For stable project settings, add [`.oxyaml.toml`](/docs/cli/config/).

## Connect your editor

Install the [VS Code extension](/docs/editors/vscode/) or configure your editor to launch the server with the command below. Open a YAML document to see diagnostics and completion.

```sh
oxyaml --stdio
```

For project-specific validation, [associate a schema](/docs/configuration/schemas/) with the file.
