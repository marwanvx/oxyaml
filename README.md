# oxyaml

A fast YAML language server written in Rust. Drop-in replacement for
[yaml-language-server](https://github.com/redhat-developer/yaml-language-server): same settings,
same schemas (SchemaStore, Kubernetes, CRDs), same diagnostics, without Node.js.

> **Status: under construction (pre-alpha).** The integrations below build from source. [Project plan](docs/PLAN.md)

## Why
On large files yaml-language-server takes seconds to update diagnostics after each edit and over a
gigabyte of memory. Measured numbers and the commands behind them: [STATUS.md](STATUS.md).
oxyaml's targets: [performance budgets](docs/PLAN.md#performance-budgets).

## Check YAML in pre-commit and GitHub Actions

`oxyaml check` reads `.oxyaml.toml` from your project. To check staged YAML files, install Rust with
rustup and add this to `.pre-commit-config.yaml`, replacing `OXYAML_SHA` with an oxyaml commit SHA.
Then run `pre-commit install`.

```yaml
repos:
  - repo: https://github.com/marwanvx/oxyaml
    rev: OXYAML_SHA
    hooks:
      - id: oxyaml-check
```

In a GitHub Actions workflow, check out your repository before running the action. Replace
`OXYAML_SHA` with the oxyaml commit SHA in this example too.

```yaml
name: Check YAML
on: [push, pull_request]
permissions:
  contents: read
jobs:
  yaml:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
      - uses: marwanvx/oxyaml@OXYAML_SHA
        with:
          paths: .github/workflows
          format: text
```

`paths` defaults to `.` and accepts one file or directory per line. `config` overrides
`.oxyaml.toml`, and `version` overrides the action ref with a Git tag, branch, or commit SHA.
`format` defaults to `sarif`, which writes a report at the `sarif-path` output. To publish it to
GitHub code scanning, use `upload-sarif: 'true'` with SARIF output and grant `security-events: write`
(`actions: read` is also required for private repositories). Set `fail-on-error: 'false'` to report
validation errors without failing the job.

## Editors
- [Claude Code](editors/claude-code/README.md) (LSP plugin)
- [Neovim](docs/editors/neovim.md) (`nvim-lspconfig` / `mason.nvim`)
- [Helix](docs/editors/helix.md) (`languages.toml`)
- [Sublime Text](docs/editors/sublime.md) (`LSP` / `LSP-yaml`)
- [Emacs](docs/editors/emacs.md) (`eglot` / `lsp-mode`)

## Contributing
[CONTRIBUTING.md](CONTRIBUTING.md) · [SECURITY.md](SECURITY.md) · [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) · [CHANGELOG.md](CHANGELOG.md)

## License
MIT OR Apache-2.0.
