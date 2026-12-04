# Differences from yaml-language-server

oxyaml uses the same YAML settings and schema associations as yaml-language-server. These differences can matter when switching editors, moving a configuration, or troubleshooting validation.

## Diagnostics and formatting

- oxyaml starts validating when a worker is free. yaml-language-server waits 200 ms after a change. oxyaml cancels work for older versions as you keep typing.
- Editors that support pull diagnostics can ask for results when they need them. Other editors receive diagnostics automatically.
- oxyaml accepts a nonzero indentation size supplied by the editor in a formatting request.

## Schemas and settings

- HTTPS schema downloads verify certificates against the operating system’s trust store by default. You can set `http.proxyStrictSSL` explicitly.
- oxyaml caches downloaded schemas for reuse. It applies limits to schema size, external references, and validation work so a file or schema can’t keep the server busy indefinitely.
- oxyaml uses the editor’s workspace settings for `yaml.validate`. Overrides that depend on the editor returning a different value for each file may behave differently.

## Editor connections

oxyaml communicates over standard input and output. Set your editor’s server command to `oxyaml --stdio`. If you maintain an editor integration, see the [LSP extensions reference](/docs/lsp-extensions/).

[Full compatibility notes and regression tests on GitHub](https://github.com/marwanvx/oxyaml/blob/main/docs/DIFFERENCES.md)
