# oxyaml

[English](README.md) | [简体中文](README.zh-CN.md) | [日本語](README.ja.md) | [한국어](README.ko.md) | [Español](README.es.md) | [Português](README.pt-BR.md)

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

**用 Rust 编写的高速 YAML 语言服务器和命令行检查工具。**

oxyaml 在你编辑时依据 JSON Schema 校验 YAML，并能在 CI 中运行同样的检查。它可以直接替换 yaml-language-server（Red Hat YAML 扩展背后的引擎）：设置相同，Schema 相同，无需 Node.js；处理大文件时，编辑响应最高快 400 倍，内存占用仅为其 1/15。

<img alt="oxyaml check 发现了拼错的 runs-on 键、类型错误和 YAML 语法错误" src="docs/assets/check-demo.png" width="760">

[官网](https://oxyaml.velixsoft.net)

## 基准测试

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/benchmark-dark.svg">
  <img alt="从编辑到出诊断：oxyaml 2.6 ms，yaml-language-server 1,040 ms。从打开到出诊断：oxyaml 103 ms，yaml-language-server 1,064 ms。峰值内存：oxyaml 91.4 MB，yaml-language-server 1,345 MB。" src="docs/assets/benchmark-light.svg">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/benchmark-table-dark.png">
  <img alt="oxyaml 与 yaml-language-server 对比。大文件（50,000 行）：编辑 2.6 ms 对 1,040 ms（快 400 倍），打开 103 ms 对 1,064 ms，补全 1 ms 对 81.1 ms，峰值内存 91.4 MB 对 1,345 MB。小文件（500 行）：编辑 0.3 ms 对 214 ms，启动 2.6 ms 对 230 ms，峰值内存 16.6 MB 对 123 MB。" src="docs/assets/benchmark-table-light.png">
</picture>

在 GitHub Actions 运行器上测得，取 5 次会话的中位数。复现方法： [docs/benchmarks.md](docs/benchmarks.md).

## 主要特性

- 依据 JSON Schema、SchemaStore 和 Kubernetes Schema（包括自定义资源定义 CRD）校验 YAML 1.1 和 1.2。
- 支持基于 Schema 的补全和悬停提示、文档格式化、输入时自动缩进以及代码操作。
- 支持文档符号、折叠和链接导航，并可同时重命名锚点及其别名。
- 沿用你的 yaml-language-server 设置和 Schema modeline。原生二进制文件无需 Node.js 即可运行。
- 用 `oxyaml check` 检查文件和目录，并以文本、JSON 或 SARIF 格式输出诊断。
- 处理恶意 YAML 和 Schema 时，限制别名展开和 Schema 校验的工作量。

## 安装

提供适用于 Linux、macOS 和 Windows（x86-64 与 ARM64）的预编译二进制文件。

| 方式 | 命令或下载 |
| --- | --- |
| <img src="docs/assets/icons/terminal.svg" height="16" alt=""> Shell（Linux 和 macOS） | `curl -fsSL https://github.com/marwanvx/oxyaml/releases/latest/download/oxyaml-installer.sh \| sh` |
| <img src="docs/assets/icons/terminal.svg" height="16" alt=""> PowerShell（Windows） | `irm https://github.com/marwanvx/oxyaml/releases/latest/download/oxyaml-installer.ps1 \| iex` |
| <img src="docs/assets/icons/homebrew.svg" height="16" alt=""> Homebrew | `brew install marwanvx/tap/oxyaml` |
| <img src="docs/assets/icons/npm.svg" height="16" alt=""> npm | `npm install -g @marwanvx/oxyaml` 会安装 `oxyaml` 命令。 |
| <img src="docs/assets/icons/pypi.svg" height="16" alt=""> PyPI | `pip install oxyaml` 或 `pipx install oxyaml`。也可通过 `uvx oxyaml check` 运行。 |
| <img src="docs/assets/icons/docker.svg" height="16" alt=""> Docker | `docker run --rm -v "$PWD:/work" ghcr.io/marwanvx/oxyaml check .` |
| <img src="docs/assets/icons/winget.png" height="16" alt=""> WinGet | `marwanvx.oxyaml` 正在等待审核（[软件包提交](https://github.com/microsoft/winget-pkgs/pull/497442)）。在此之前请使用 PowerShell 安装脚本。 |
| <img src="docs/assets/icons/rust.svg" height="16" alt=""> Cargo | `cargo install --locked oxyaml` （或用 `cargo binstall oxyaml` 安装预编译二进制文件）。 |
| <img src="docs/assets/icons/download.svg" height="16" alt=""> 预编译&nbsp;压缩包 | 从下列页面下载适合你平台的压缩包： [GitHub Releases](https://github.com/marwanvx/oxyaml/releases). |

## 编辑器设置

| 编辑器或编码助手 | 设置 |
| --- | --- |
| <img src="docs/assets/icons/vscode.svg" height="16" alt=""> [VS Code](editors/vscode/README.md) | 从 VS Code Marketplace 安装 [oxyaml](https://marketplace.visualstudio.com/items?itemName=marwanvx.oxyaml)。扩展已内置二进制文件。 |
| <img src="docs/assets/icons/cursor.svg" height="16" alt=""> Cursor<br><img src="docs/assets/icons/vscodium.svg" height="16" alt=""> VSCodium<br><img src="docs/assets/icons/windsurf.svg" height="16" alt=""> Windsurf | 从 [Open VSX](https://open-vsx.org/extension/marwanvx/oxyaml) 安装扩展。 |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/icons/zed-dark.svg"><img src="docs/assets/icons/zed.svg" height="16" alt=""></picture> Zed | 商店上架即将推出。请[安装开发版扩展](editors/zed/README.md#local-development)。 |
| <img src="docs/assets/icons/neovim.svg" height="16" alt=""> Neovim | 参见 [Neovim](docs/editors/neovim.md) 指南。 |
| <img src="docs/assets/icons/helix.svg" height="16" alt=""> Helix | 参见 [Helix](docs/editors/helix.md) 指南。 |
| <img src="docs/assets/icons/sublime-text.svg" height="16" alt=""> Sublime Text | 参见 [Sublime Text](docs/editors/sublime.md) 指南。 |
| <img src="docs/assets/icons/emacs.svg" height="16" alt=""> Emacs | 参见 [Emacs](docs/editors/emacs.md) 指南。 |
| <img src="docs/assets/icons/claude-code.svg" height="16" alt=""> Claude Code | 安装 [`oxyaml-lsp` 插件](editors/claude-code/README.md#install)。 |

如果你已在使用 yaml-language-server，只需把编辑器的服务器命令改为 `oxyaml --stdio`，并保留 `yaml.*` 设置和 Schema modeline。在 VS Code 中，按扩展的提示为当前工作区禁用 Red Hat YAML；如果你显式指定过默认 YAML 格式化程序，也请一并切换。详见[行为差异](docs/DIFFERENCES.md)和[编辑器集成方：LSP 扩展](docs/lsp-extensions.md)。

## 命令行

### 用法

运行 `oxyaml check [PATH...]` 校验文件或目录。未指定路径时，检查当前目录。完整选项请运行 `oxyaml check --help`。

```sh
oxyaml check .
```

检查器会使用当前目录或其父目录中最近的 `.oxyaml.toml`。也可用 `--config <FILE>` 显式指定配置文件。

### 退出码

| 退出码 | 含义 |
| --- | --- |
| `0` | 无错误。仅有警告时视为通过。 |
| `1` | 存在校验错误或检查失败，例如输入无法读取或配置无效。 |
| `2` | 传给 `check` 的命令行参数无效。 |

### 输出格式

默认输出格式为 `text`。用 `--format` 可选择 JSON 或 SARIF。

```sh
oxyaml check --format json .github/workflows
oxyaml check --format sarif . > oxyaml.sarif
```

## CI

### GitHub Actions

添加此工作流，即可在推送和拉取请求时检查仓库中的 YAML。在受支持的运行器上，带发布标签的 action 会下载并校验预编译二进制文件。参见 [action 输入参数](action.yml)。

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

把该 hook 添加到 `.pre-commit-config.yaml`，然后运行 `pre-commit install`。该 hook 会安装预编译的 PyPI wheel，因此无需 Rust 工具链。

```yaml
repos:
  - repo: https://github.com/marwanvx/oxyaml-pre-commit
    rev: v1.2.0
    hooks:
      - id: oxyaml-check
```

运行 `pre-commit autoupdate` 即可获取新版本。

### GitLab CI

使用容器镜像，并将 entrypoint 设为空：

```yaml
yaml:
  image:
    name: ghcr.io/marwanvx/oxyaml
    entrypoint: [""]
  script:
    - oxyaml check .
```

## 配置

oxyaml 接受与 yaml-language-server 相同的 `yaml.*` 设置，包括用于文件关联的 `yaml.schemas` 和用于格式化的 `yaml.format.*`。在命令行中，请在 `.oxyaml.toml` 里使用 `[yaml]`、`[yaml.schemas]` 等 TOML 段。参见[设置参考](editors/vscode/README.md#settings)。

## 路线图

[路线图 issue](https://github.com/marwanvx/oxyaml/issues?q=label%3Aroadmap) 涵盖：yamllint 规则、Helm 模板、零配置 Kubernetes Schema、GitHub Actions 表达式、跨文件 `$ref` 导航、内嵌提示和语义标记、Python 与 Node API、网页 Playground、`oxyaml check --fix`、`oxyaml schema infer` 以及 MCP 服务器。

## 参与贡献

如何报告 bug 和提交改动，请参阅[贡献指南](CONTRIBUTING.md)。安全问题请参阅[安全策略](SECURITY.md)。

## 支持

如果 oxyaml 帮你节省了时间，欢迎[给仓库点个 star](https://github.com/marwanvx/oxyaml)，或请我喝杯咖啡：

[![Support me on Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/W4Y52BT776)

## 致谢

- [yaml-language-server](https://github.com/redhat-developer/yaml-language-server) 是 oxyaml 编辑器行为的参照，也是一致性测试的基准。
- [eemeli/yaml](https://github.com/eemeli/yaml) 是 Rust YAML 解析器移植的基础。

<a id="license"></a>
## 许可证

可任选 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 许可证。
