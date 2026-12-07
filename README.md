# oxyaml

[English](README.md) | [简体中文](README.zh-CN.md) | [日本語](README.ja.md) | [한국어](README.ko.md) | [Español](README.es.md) | [Português](README.pt-BR.md)

[![CI](https://img.shields.io/github/actions/workflow/status/marwanvx/oxyaml/ci.yml?branch=main&label=CI)](https://github.com/marwanvx/oxyaml/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/marwanvx/oxyaml)](https://github.com/marwanvx/oxyaml/releases/latest)
[![MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)
[![crates.io](https://img.shields.io/crates/v/oxyaml)](https://crates.io/crates/oxyaml)
[![PyPI](https://img.shields.io/pypi/v/oxyaml)](https://pypi.org/project/oxyaml/)
[![npm](https://img.shields.io/npm/v/%40marwanvx%2Foxyaml)](https://npmjs.com/package/@marwanvx/oxyaml)
[![VS Code Marketplace](https://img.shields.io/badge/VS%20Code-Marketplace-007ACC)](https://marketplace.visualstudio.com/items?itemName=marwanvx.oxyaml)
[![Open VSX](https://img.shields.io/open-vsx/v/marwanvx/oxyaml)](https://open-vsx.org/extension/marwanvx/oxyaml)

[![Support me on Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/W4Y52BT776)

**A fast YAML language server and command-line checker, written in Rust.**

oxyaml validates YAML against JSON Schema as you edit and runs the same checks in CI. It is a
drop-in replacement for yaml-language-server (the engine behind Red Hat's YAML extension): same
settings, same schemas, no Node.js, and up to 400× faster edits with 15× less memory on large files.

<img alt="oxyaml check finds a misspelled runs-on key, a wrong type and a YAML syntax error" src="docs/assets/check-demo.png" width="760">

[Website](https://oxyaml.velixsoft.net)

## Benchmarks

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/benchmark-dark.svg">
  <img alt="Edit to diagnostics: oxyaml 2.6 ms, yaml-language-server 1,040 ms. Open to diagnostics: oxyaml 103 ms, yaml-language-server 1,064 ms. Peak memory: oxyaml 91.4 MB, yaml-language-server 1,345 MB." src="docs/assets/benchmark-light.svg">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/benchmark-table-dark.png">
  <img alt="oxyaml vs yaml-language-server. Big file (50,000 lines): edit 2.6 ms vs 1,040 ms (400x faster), open 103 ms vs 1,064 ms, completion 1 ms vs 81.1 ms, peak memory 91.4 MB vs 1,345 MB. Small file (500 lines): edit 0.3 ms vs 214 ms, startup 2.6 ms vs 230 ms, peak memory 16.6 MB vs 123 MB." src="docs/assets/benchmark-table-light.png">
</picture>

Measured on a GitHub Actions runner, median of 5 sessions. How to reproduce: [docs/benchmarks.md](docs/benchmarks.md).

## Highlights

- Validate YAML 1.1 and 1.2 with JSON Schema, SchemaStore, and Kubernetes schemas, including custom resource definitions (CRDs).
- Get schema-aware completion and hover, document formatting, indentation as you type, and code actions.
- Navigate with document symbols, folding, and links. Rename anchors and their aliases together.
- Keep your yaml-language-server settings and schema modelines. The native binary runs without Node.js.
- Check files and directories with `oxyaml check` and report diagnostics as text, JSON, or SARIF.
- Bound alias expansion and schema validation work when processing hostile YAML and schemas.

## Installation

Prebuilt binaries are available for Linux, macOS, and Windows on x86-64 and ARM64.

| Method | Command or download |
| --- | --- |
| <img src="docs/assets/icons/terminal.svg" height="16" alt=""> Shell (Linux and macOS) | `curl -fsSL https://github.com/marwanvx/oxyaml/releases/latest/download/oxyaml-installer.sh \| sh` |
| <img src="docs/assets/icons/terminal.svg" height="16" alt=""> PowerShell (Windows) | `irm https://github.com/marwanvx/oxyaml/releases/latest/download/oxyaml-installer.ps1 \| iex` |
| <img src="docs/assets/icons/homebrew.svg" height="16" alt=""> Homebrew | `brew install marwanvx/tap/oxyaml` |
| <img src="docs/assets/icons/npm.svg" height="16" alt=""> npm | `npm install -g @marwanvx/oxyaml` installs the `oxyaml` command. |
| <img src="docs/assets/icons/pypi.svg" height="16" alt=""> PyPI | `pip install oxyaml` or `pipx install oxyaml`. Run via `uvx oxyaml check`. |
| <img src="docs/assets/icons/docker.svg" height="16" alt=""> Docker | `docker run --rm -v "$PWD:/work" ghcr.io/marwanvx/oxyaml check .` |
| <img src="docs/assets/icons/winget.png" height="16" alt=""> WinGet | `marwanvx.oxyaml` is waiting for review ([package submission](https://github.com/microsoft/winget-pkgs/pull/497442)). Until then, use the PowerShell installer. |
| <img src="docs/assets/icons/rust.svg" height="16" alt=""> Cargo | `cargo install --locked oxyaml` (or `cargo binstall oxyaml` for the prebuilt binary). |
| <img src="docs/assets/icons/download.svg" height="16" alt=""> Prebuilt&nbsp;archives | Download an archive for your platform from [GitHub Releases](https://github.com/marwanvx/oxyaml/releases). |

## Editor setup

| Editor or coding assistant | Setup |
| --- | --- |
| <img src="docs/assets/icons/vscode.svg" height="16" alt=""> [VS Code](editors/vscode/README.md) | Install [oxyaml from the VS Code Marketplace](https://marketplace.visualstudio.com/items?itemName=marwanvx.oxyaml). The extension bundles the binary. |
| <img src="docs/assets/icons/cursor.svg" height="16" alt=""> Cursor<br><img src="docs/assets/icons/vscodium.svg" height="16" alt=""> VSCodium<br><img src="docs/assets/icons/windsurf.svg" height="16" alt=""> Windsurf | Install the extension from [Open VSX](https://open-vsx.org/extension/marwanvx/oxyaml). |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/icons/zed-dark.svg"><img src="docs/assets/icons/zed.svg" height="16" alt=""></picture> Zed | Store listing coming soon. [Install the development extension](editors/zed/README.md#local-development). |
| <img src="docs/assets/icons/neovim.svg" height="16" alt=""> Neovim | Follow the [Neovim](docs/editors/neovim.md) guide. |
| <img src="docs/assets/icons/helix.svg" height="16" alt=""> Helix | Follow the [Helix](docs/editors/helix.md) guide. |
| <img src="docs/assets/icons/sublime-text.svg" height="16" alt=""> Sublime Text | Follow the [Sublime Text](docs/editors/sublime.md) guide. |
| <img src="docs/assets/icons/emacs.svg" height="16" alt=""> Emacs | Follow the [Emacs](docs/editors/emacs.md) guide. |
| <img src="docs/assets/icons/claude-code.svg" height="16" alt=""> Claude Code | Install the [`oxyaml-lsp` plugin](editors/claude-code/README.md#install). |

If you already use yaml-language-server, change your editor's server command to `oxyaml --stdio`
and keep your `yaml.*` settings and schema modelines. In VS Code, use the extension's prompt
to disable Red Hat YAML for the workspace and switch the default YAML formatter if you set it
explicitly. See the [behaviour differences](docs/DIFFERENCES.md) and
[Editor integrators: LSP extensions](docs/lsp-extensions.md).

## Command line

### Usage

Run `oxyaml check [PATH...]` to validate files or directories. With no paths, it checks the
current directory. For all options, run `oxyaml check --help`.

```sh
oxyaml check .
```

The checker uses the nearest `.oxyaml.toml` in the current directory or its parents. Pass
`--config <FILE>` to select a file explicitly.

Use `-` to check standard input, for example rendered Helm output. `--stdin-filename` sets the
name that schema associations match (default `stdin.yaml`). A directory walk skips the
`templates/` folder of each Helm chart, because templates are not YAML until Helm renders them.

```sh
helm template my-release ./chart | oxyaml check - --stdin-filename rendered.yaml
```

### Exit codes

| Exit code | Meaning |
| --- | --- |
| `0` | No errors. Warnings alone pass. |
| `1` | Validation errors or a check failure, such as an unreadable input or invalid config. |
| `2` | Invalid command-line arguments to `check`. |

### Output formats

The default output format is `text`. Use `--format` to select JSON or SARIF.

```sh
oxyaml check --format json .github/workflows
oxyaml check --format sarif . > oxyaml.sarif
```

## CI

### GitHub Actions

Add this workflow to check your repository's YAML on pushes and pull requests. On supported runners
the release-tagged action downloads and verifies a prebuilt binary. See the [action inputs](action.yml).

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
      - uses: marwanvx/oxyaml@v1 # moves to the latest 1.x release
        with:
          format: text
```

### pre-commit

Add the hook to `.pre-commit-config.yaml` and run `pre-commit install`. The hook installs the
prebuilt PyPI wheel, so it runs without a Rust toolchain.

```yaml
repos:
  - repo: https://github.com/marwanvx/oxyaml-pre-commit
    rev: v1.2.0
    hooks:
      - id: oxyaml-check
```

Run `pre-commit autoupdate` to get new versions.

### GitLab CI

Use the container image with an empty entrypoint:

```yaml
yaml:
  image:
    name: ghcr.io/marwanvx/oxyaml
    entrypoint: [""]
  script:
    - oxyaml check .
```

## Configuration

oxyaml accepts the same `yaml.*` settings as yaml-language-server, including `yaml.schemas`
for file associations and `yaml.format.*` for formatting. For the CLI, use TOML sections such
as `[yaml]` and `[yaml.schemas]` in `.oxyaml.toml`. See the [settings reference](editors/vscode/README.md#settings).

## Roadmap

The [roadmap issues](https://github.com/marwanvx/oxyaml/issues?q=label%3Aroadmap) cover yamllint
rules, Helm templates, zero-config Kubernetes schemas, GitHub Actions expressions, cross-file
`$ref` navigation, inlay hints and semantic tokens, Python and Node APIs, a web playground,
`oxyaml check --fix`, `oxyaml schema infer`, and an MCP server.

## Contributing

See the [contribution guide](CONTRIBUTING.md) for how to report bugs and submit changes. For
security reports, see the [security policy](SECURITY.md).

## Support

If oxyaml saves you time, [star the repository](https://github.com/marwanvx/oxyaml) or buy me a coffee:

[![Support me on Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/W4Y52BT776)

## Acknowledgements

- [yaml-language-server](https://github.com/redhat-developer/yaml-language-server) is the reference for oxyaml's editor behaviour and the oracle for parity tests.
- [eemeli/yaml](https://github.com/eemeli/yaml) is the basis for the Rust YAML parser port.

## License

Licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
