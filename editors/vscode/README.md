# oxyaml for Visual Studio Code

Fast YAML language support powered by the native `oxyaml` binary (`oxyaml --stdio`), with no Node.js runtime dependency.

## Settings

`oxyaml` reads the standard `yaml.*` settings (matching `redhat.vscode-yaml`), plus:

- `oxyaml.path`: optional path to a custom `oxyaml` executable (overrides the bundled binary in trusted workspaces).
- `oxyaml.trace.server`: trace LSP communication (`off`, `messages`, `verbose`).

## Coexistence with Red Hat YAML

If `redhat.vscode-yaml` is enabled, `oxyaml` does not start a language server and prompts you to disable `redhat.vscode-yaml` for the workspace. Once disabled, `oxyaml` starts automatically.

## Development and packaging

```bash
npm ci
npm run typecheck
npm run lint
npm run bundle
npm run vsce:package -- --target linux-x64 --binary ../../target/release/oxyaml
```

Integration tests (`@vscode/test-electron`, run under `xvfb-run` on headless Linux):

```bash
npm test
```
