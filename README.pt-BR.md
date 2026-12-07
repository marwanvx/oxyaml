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

**Um servidor de linguagem YAML rápido e um verificador de linha de comando, escritos em Rust.**

O oxyaml valida YAML com JSON Schema enquanto você edita e executa as mesmas verificações no CI. É um
substituto direto do yaml-language-server (o motor por trás da extensão YAML da Red Hat): mesmas
configurações, mesmos schemas, sem Node.js, com edições até 400× mais rápidas e 15× menos memória em arquivos grandes.

<img alt="oxyaml check encontra uma chave runs-on com erro de digitação, um tipo incorreto e um erro de sintaxe YAML" src="docs/assets/check-demo.png" width="760">

[Site](https://oxyaml.velixsoft.net)

## Benchmarks

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/benchmark-dark.svg">
  <img alt="Da edição aos diagnósticos: oxyaml 2.6 ms, yaml-language-server 1,040 ms. Da abertura aos diagnósticos: oxyaml 103 ms, yaml-language-server 1,064 ms. Pico de memória: oxyaml 91.4 MB, yaml-language-server 1,345 MB." src="docs/assets/benchmark-light.svg">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/benchmark-table-dark.png">
  <img alt="oxyaml vs yaml-language-server. Arquivo grande (50,000 linhas): edição 2.6 ms vs 1,040 ms (400x mais rápido), abertura 103 ms vs 1,064 ms, autocompletar 1 ms vs 81.1 ms, pico de memória 91.4 MB vs 1,345 MB. Arquivo pequeno (500 linhas): edição 0.3 ms vs 214 ms, inicialização 2.6 ms vs 230 ms, pico de memória 16.6 MB vs 123 MB." src="docs/assets/benchmark-table-light.png">
</picture>

Medido em um runner do GitHub Actions, mediana de 5 sessões. Como reproduzir: [docs/benchmarks.md](docs/benchmarks.md).

## Destaques

- Valide YAML 1.1 e 1.2 com JSON Schema, SchemaStore e schemas do Kubernetes, incluindo custom resource definitions (CRDs).
- Tenha autocompletar e hover com reconhecimento de schema, formatação de documentos, indentação enquanto digita e code actions.
- Navegue com símbolos do documento, dobramento e links. Renomeie âncoras e seus aliases juntos.
- Mantenha suas configurações do yaml-language-server e as modelines de schema. O binário nativo roda sem Node.js.
- Verifique arquivos e diretórios com `oxyaml check` e exporte os diagnósticos como texto, JSON ou SARIF.
- Limite a expansão de aliases e o trabalho de validação de schema ao processar YAML e schemas hostis.

## Instalação

Há binários pré-compilados para Linux, macOS e Windows em x86-64 e ARM64.

| Método | Comando ou download |
| --- | --- |
| <img src="docs/assets/icons/terminal.svg" height="16" alt=""> Shell (Linux e macOS) | `curl -fsSL https://github.com/marwanvx/oxyaml/releases/latest/download/oxyaml-installer.sh \| sh` |
| <img src="docs/assets/icons/terminal.svg" height="16" alt=""> PowerShell (Windows) | `irm https://github.com/marwanvx/oxyaml/releases/latest/download/oxyaml-installer.ps1 \| iex` |
| <img src="docs/assets/icons/homebrew.svg" height="16" alt=""> Homebrew | `brew install marwanvx/tap/oxyaml` |
| <img src="docs/assets/icons/npm.svg" height="16" alt=""> npm | `npm install -g @marwanvx/oxyaml` instala o comando `oxyaml`. |
| <img src="docs/assets/icons/pypi.svg" height="16" alt=""> PyPI | `pip install oxyaml` ou `pipx install oxyaml`. Execute com `uvx oxyaml check`. |
| <img src="docs/assets/icons/docker.svg" height="16" alt=""> Docker | `docker run --rm -v "$PWD:/work" ghcr.io/marwanvx/oxyaml check .` |
| <img src="docs/assets/icons/winget.png" height="16" alt=""> WinGet | `marwanvx.oxyaml` está aguardando revisão ([envio do pacote](https://github.com/microsoft/winget-pkgs/pull/497442)). Até lá, use o instalador do PowerShell. |
| <img src="docs/assets/icons/rust.svg" height="16" alt=""> Cargo | `cargo install --locked oxyaml` (ou `cargo binstall oxyaml` para o binário pré-compilado). |
| <img src="docs/assets/icons/download.svg" height="16" alt=""> Arquivos&nbsp;pré-compilados | Baixe o arquivo da sua plataforma em [GitHub Releases](https://github.com/marwanvx/oxyaml/releases). |

## Configuração do editor

| Editor ou assistente de código | Configuração |
| --- | --- |
| <img src="docs/assets/icons/vscode.svg" height="16" alt=""> [VS Code](editors/vscode/README.md) | Instale o [oxyaml pelo VS Code Marketplace](https://marketplace.visualstudio.com/items?itemName=marwanvx.oxyaml). A extensão já inclui o binário. |
| <img src="docs/assets/icons/cursor.svg" height="16" alt=""> Cursor<br><img src="docs/assets/icons/vscodium.svg" height="16" alt=""> VSCodium<br><img src="docs/assets/icons/windsurf.svg" height="16" alt=""> Windsurf | Instale a extensão pelo [Open VSX](https://open-vsx.org/extension/marwanvx/oxyaml). |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/icons/zed-dark.svg"><img src="docs/assets/icons/zed.svg" height="16" alt=""></picture> Zed | Publicação na loja em breve. [Instale a extensão de desenvolvimento](editors/zed/README.md#local-development). |
| <img src="docs/assets/icons/neovim.svg" height="16" alt=""> Neovim | Siga o guia do [Neovim](docs/editors/neovim.md). |
| <img src="docs/assets/icons/helix.svg" height="16" alt=""> Helix | Siga o guia do [Helix](docs/editors/helix.md). |
| <img src="docs/assets/icons/sublime-text.svg" height="16" alt=""> Sublime Text | Siga o guia do [Sublime Text](docs/editors/sublime.md). |
| <img src="docs/assets/icons/emacs.svg" height="16" alt=""> Emacs | Siga o guia do [Emacs](docs/editors/emacs.md). |
| <img src="docs/assets/icons/claude-code.svg" height="16" alt=""> Claude Code | Instale o [plugin `oxyaml-lsp`](editors/claude-code/README.md#install). |

Se você já usa o yaml-language-server, troque o comando do servidor no seu editor para `oxyaml --stdio`
e mantenha suas configurações `yaml.*` e as modelines de schema. No VS Code, use o aviso da extensão
para desativar o Red Hat YAML no workspace e trocar o formatador YAML padrão, caso você o tenha definido
explicitamente. Veja as [diferenças de comportamento](docs/DIFFERENCES.md) e
[Integradores de editores: extensões LSP](docs/lsp-extensions.md).

## Linha de comando

### Uso

Execute `oxyaml check [PATH...]` para validar arquivos ou diretórios. Sem caminhos, ele verifica o
diretório atual. Para ver todas as opções, execute `oxyaml check --help`.

```sh
oxyaml check .
```

O verificador usa o `.oxyaml.toml` mais próximo no diretório atual ou nos diretórios pai. Passe
`--config <FILE>` para escolher um arquivo explicitamente.

### Códigos de saída

| Código de saída | Significado |
| --- | --- |
| `0` | Sem erros. Apenas avisos não reprovam. |
| `1` | Erros de validação ou falha na verificação, como uma entrada ilegível ou configuração inválida. |
| `2` | Argumentos de linha de comando inválidos para `check`. |

### Formatos de saída

O formato de saída padrão é `text`. Use `--format` para escolher JSON ou SARIF.

```sh
oxyaml check --format json .github/workflows
oxyaml check --format sarif . > oxyaml.sarif
```

## CI

### GitHub Actions

Adicione este workflow para verificar o YAML do seu repositório em pushes e pull requests. Nos runners
suportados, a action com tag de release baixa e verifica um binário pré-compilado. Veja os [inputs da action](action.yml).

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

Adicione o hook ao `.pre-commit-config.yaml` e execute `pre-commit install`. O hook instala o
wheel pré-compilado do PyPI, então funciona sem uma toolchain Rust.

```yaml
repos:
  - repo: https://github.com/marwanvx/oxyaml-pre-commit
    rev: v1.2.0
    hooks:
      - id: oxyaml-check
```

Execute `pre-commit autoupdate` para obter novas versões.

### GitLab CI

Use a imagem de contêiner com entrypoint vazio:

```yaml
yaml:
  image:
    name: ghcr.io/marwanvx/oxyaml
    entrypoint: [""]
  script:
    - oxyaml check .
```

## Configuração

O oxyaml aceita as mesmas configurações `yaml.*` do yaml-language-server, incluindo `yaml.schemas`
para associações de arquivos e `yaml.format.*` para formatação. Na CLI, use seções TOML como
`[yaml]` e `[yaml.schemas]` no `.oxyaml.toml`. Veja a [referência de configurações](editors/vscode/README.md#settings).

## Roadmap

As [issues do roadmap](https://github.com/marwanvx/oxyaml/issues?q=label%3Aroadmap) incluem regras do yamllint,
templates Helm, schemas do Kubernetes sem configuração, expressões do GitHub Actions, navegação de
`$ref` entre arquivos, inlay hints e semantic tokens, APIs para Python e Node, um playground web,
`oxyaml check --fix`, `oxyaml schema infer` e um servidor MCP.

## Contribuindo

Veja o [guia de contribuição](CONTRIBUTING.md) para saber como reportar bugs e enviar mudanças. Para
relatos de segurança, consulte a [política de segurança](SECURITY.md).

## Apoio

Se o oxyaml economiza o seu tempo, [dê uma estrela no repositório](https://github.com/marwanvx/oxyaml) ou me pague um café:

[![Support me on Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/W4Y52BT776)

## Agradecimentos

- [yaml-language-server](https://github.com/redhat-developer/yaml-language-server) é a referência para o comportamento do oxyaml no editor e o oráculo dos testes de paridade.
- [eemeli/yaml](https://github.com/eemeli/yaml) é a base do port do parser YAML em Rust.

<a id="license"></a>
## Licença

Licenciado sob [MIT](LICENSE-MIT) ou [Apache-2.0](LICENSE-APACHE), à sua escolha.
