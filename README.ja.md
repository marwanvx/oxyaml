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

**Rust で書かれた、高速な YAML 言語サーバー兼コマンドラインチェッカー。**

oxyaml は編集中に YAML を JSON Schema で検証し、同じチェックを CI でも実行できます。
yaml-language-server (Red Hat の YAML 拡張機能のエンジン) のドロップイン代替で、設定もスキーマも同じまま、
Node.js は不要です。大きなファイルでは、編集が最大 400× 高速になり、メモリ使用量は 15× 少なくなります。

<img alt="oxyaml check が、runs-on キーのスペルミス、型の誤り、YAML の構文エラーを検出している" src="docs/assets/check-demo.png" width="760">

[Website](https://oxyaml.velixsoft.net)

<a id="benchmarks"></a>

## ベンチマーク

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/benchmark-dark.svg">
  <img alt="編集から診断まで: oxyaml 2.6 ms、yaml-language-server 1,040 ms。ファイルを開いてから診断まで: oxyaml 103 ms、yaml-language-server 1,064 ms。ピークメモリ: oxyaml 91.4 MB、yaml-language-server 1,345 MB。" src="docs/assets/benchmark-light.svg">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/benchmark-table-dark.png">
  <img alt="oxyaml と yaml-language-server の比較。大きなファイル (50,000 行): 編集 2.6 ms 対 1,040 ms (400x 高速)、オープン 103 ms 対 1,064 ms、補完 1 ms 対 81.1 ms、ピークメモリ 91.4 MB 対 1,345 MB。小さなファイル (500 行): 編集 0.3 ms 対 214 ms、起動 2.6 ms 対 230 ms、ピークメモリ 16.6 MB 対 123 MB。" src="docs/assets/benchmark-table-light.png">
</picture>

GitHub Actions ランナーで計測 (5 セッションの中央値)。再現方法: [docs/benchmarks.md](docs/benchmarks.md).

<a id="highlights"></a>

## 主な特長

- YAML 1.1 と 1.2 を、JSON Schema、SchemaStore、Kubernetes スキーマ (カスタムリソース定義 (CRD) を含む) で検証します。
- スキーマを認識した補完とホバー、ドキュメントの整形、入力中のインデント、コードアクションを利用できます。
- ドキュメントシンボル、折りたたみ、リンクでナビゲートできます。アンカーとそのエイリアスをまとめてリネームできます。
- yaml-language-server の設定とスキーマのモードラインをそのまま使えます。ネイティブバイナリなので Node.js なしで動作します。
- `oxyaml check` でファイルやディレクトリを検査し、診断結果をテキスト、JSON、SARIF で出力できます。
- 悪意のある YAML やスキーマを処理する際に、エイリアス展開とスキーマ検証の作業量に上限を設けています。

<a id="installation"></a>

## インストール

ビルド済みバイナリは、x86-64 と ARM64 の Linux、macOS、Windows 向けに提供しています。

| 方法 | コマンドまたはダウンロード |
| --- | --- |
| <img src="docs/assets/icons/terminal.svg" height="16" alt=""> Shell (Linux and macOS) | `curl -fsSL https://github.com/marwanvx/oxyaml/releases/latest/download/oxyaml-installer.sh \| sh` |
| <img src="docs/assets/icons/terminal.svg" height="16" alt=""> PowerShell (Windows) | `irm https://github.com/marwanvx/oxyaml/releases/latest/download/oxyaml-installer.ps1 \| iex` |
| <img src="docs/assets/icons/homebrew.svg" height="16" alt=""> Homebrew | `brew install marwanvx/tap/oxyaml` |
| <img src="docs/assets/icons/npm.svg" height="16" alt=""> npm | `npm install -g @marwanvx/oxyaml` で `oxyaml` コマンドをインストールします。 |
| <img src="docs/assets/icons/pypi.svg" height="16" alt=""> PyPI | `pip install oxyaml` または `pipx install oxyaml`。 `uvx oxyaml check` で実行することもできます。 |
| <img src="docs/assets/icons/docker.svg" height="16" alt=""> Docker | `docker run --rm -v "$PWD:/work" ghcr.io/marwanvx/oxyaml check .` |
| <img src="docs/assets/icons/winget.png" height="16" alt=""> WinGet | `marwanvx.oxyaml` は審査待ちです ([パッケージの申請](https://github.com/microsoft/winget-pkgs/pull/497442))。それまでは PowerShell インストーラーを使ってください。 |
| <img src="docs/assets/icons/rust.svg" height="16" alt=""> Cargo | `cargo install --locked oxyaml` (ビルド済みバイナリを使うなら `cargo binstall oxyaml`)。 |
| <img src="docs/assets/icons/download.svg" height="16" alt=""> ビルド済みアーカイブ | お使いのプラットフォーム向けのアーカイブを [GitHub Releases](https://github.com/marwanvx/oxyaml/releases) からダウンロードします。 |

<a id="editor-setup"></a>

## エディターのセットアップ

| エディターまたはコーディングアシスタント | セットアップ |
| --- | --- |
| <img src="docs/assets/icons/vscode.svg" height="16" alt=""> [VS Code](editors/vscode/README.md) | [VS Code Marketplace の oxyaml](https://marketplace.visualstudio.com/items?itemName=marwanvx.oxyaml) をインストールします。拡張機能にバイナリが同梱されています。 |
| <img src="docs/assets/icons/cursor.svg" height="16" alt=""> Cursor<br><img src="docs/assets/icons/vscodium.svg" height="16" alt=""> VSCodium<br><img src="docs/assets/icons/windsurf.svg" height="16" alt=""> Windsurf | [Open VSX](https://open-vsx.org/extension/marwanvx/oxyaml) から拡張機能をインストールします。 |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/icons/zed-dark.svg"><img src="docs/assets/icons/zed.svg" height="16" alt=""></picture> Zed | ストアでの公開は近日予定です。[開発版の拡張機能をインストール](editors/zed/README.md#local-development)。 |
| <img src="docs/assets/icons/neovim.svg" height="16" alt=""> Neovim | [Neovim](docs/editors/neovim.md) のガイドに従ってください。 |
| <img src="docs/assets/icons/helix.svg" height="16" alt=""> Helix | [Helix](docs/editors/helix.md) のガイドに従ってください。 |
| <img src="docs/assets/icons/sublime-text.svg" height="16" alt=""> Sublime Text | [Sublime Text](docs/editors/sublime.md) のガイドに従ってください。 |
| <img src="docs/assets/icons/emacs.svg" height="16" alt=""> Emacs | [Emacs](docs/editors/emacs.md) のガイドに従ってください。 |
| <img src="docs/assets/icons/claude-code.svg" height="16" alt=""> Claude Code | [`oxyaml-lsp` プラグイン](editors/claude-code/README.md#install)をインストールします。 |

すでに yaml-language-server を使っている場合は、エディターのサーバーコマンドを `oxyaml --stdio` に変更するだけで、
`yaml.*` 設定とスキーマのモードラインはそのまま使えます。VS Code では、拡張機能のプロンプトに従って
ワークスペースの Red Hat YAML を無効にし、既定の YAML フォーマッターを明示的に設定している場合は切り替えてください。
[動作の違い](docs/DIFFERENCES.md)と
[エディター統合の開発者向け: LSP 拡張](docs/lsp-extensions.md)も参照してください。

<a id="command-line"></a>

## コマンドライン

<a id="usage"></a>

### 使い方

`oxyaml check [PATH...]` でファイルやディレクトリを検証します。パスを指定しない場合は
カレントディレクトリを検査します。すべてのオプションは `oxyaml check --help` で確認できます。

```sh
oxyaml check .
```

チェッカーは、カレントディレクトリまたはその親ディレクトリにある最も近い `.oxyaml.toml` を使います。
ファイルを明示的に指定するには `--config <FILE>` を渡します。

<a id="exit-codes"></a>

### 終了コード

| 終了コード | 意味 |
| --- | --- |
| `0` | エラーなし。警告のみの場合は成功とします。 |
| `1` | 検証エラー、または読み取れない入力や不正な設定などのチェック失敗。 |
| `2` | `check` へのコマンドライン引数が不正。 |

<a id="output-formats"></a>

### 出力形式

既定の出力形式は `text` です。JSON や SARIF を選ぶには `--format` を使います。

```sh
oxyaml check --format json .github/workflows
oxyaml check --format sarif . > oxyaml.sarif
```

<a id="ci"></a>

## CI

<a id="github-actions"></a>

### GitHub Actions

プッシュとプルリクエストでリポジトリの YAML を検査するには、次のワークフローを追加します。対応ランナーでは、
リリースタグ付きのアクションがビルド済みバイナリをダウンロードして検証します。[アクションの入力](action.yml)も参照してください。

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

<a id="pre-commit"></a>

### pre-commit

フックを `.pre-commit-config.yaml` に追加し、`pre-commit install` を実行します。フックはビルド済みの
PyPI wheel をインストールするため、Rust ツールチェーンなしで動作します。

```yaml
repos:
  - repo: https://github.com/marwanvx/oxyaml-pre-commit
    rev: v1.2.0
    hooks:
      - id: oxyaml-check
```

新しいバージョンに更新するには `pre-commit autoupdate` を実行します。

<a id="gitlab-ci"></a>

### GitLab CI

コンテナイメージを、空のエントリポイントで使います。

```yaml
yaml:
  image:
    name: ghcr.io/marwanvx/oxyaml
    entrypoint: [""]
  script:
    - oxyaml check .
```

<a id="configuration"></a>

## 設定

oxyaml は yaml-language-server と同じ `yaml.*` 設定を受け付けます。ファイルの関連付けには `yaml.schemas`、
整形には `yaml.format.*` があります。CLI では、`.oxyaml.toml` の `[yaml]` や `[yaml.schemas]` などの
TOML セクションを使います。[設定リファレンス](editors/vscode/README.md#settings)を参照してください。

<a id="roadmap"></a>

## ロードマップ

[ロードマップの issue](https://github.com/marwanvx/oxyaml/issues?q=label%3Aroadmap) では、yamllint
ルール、Helm テンプレート、設定不要の Kubernetes スキーマ、GitHub Actions の式、ファイルをまたぐ
`$ref` ナビゲーション、インレイヒントとセマンティックトークン、Python と Node の API、Web プレイグラウンド、
`oxyaml check --fix`、`oxyaml schema infer`、MCP サーバーを扱っています。

<a id="contributing"></a>

## コントリビュート

バグの報告や変更の提出方法は[コントリビューションガイド](CONTRIBUTING.md)を参照してください。
セキュリティに関する報告は[セキュリティポリシー](SECURITY.md)を参照してください。

<a id="support"></a>

## サポート

oxyaml が役に立ったら、[リポジトリにスターを付ける](https://github.com/marwanvx/oxyaml)か、コーヒーをおごってください。

[![Support me on Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/W4Y52BT776)

<a id="acknowledgements"></a>

## 謝辞

- [yaml-language-server](https://github.com/redhat-developer/yaml-language-server) は、oxyaml のエディター上の動作の基準であり、パリティテストのオラクルです。
- [eemeli/yaml](https://github.com/eemeli/yaml) は、Rust 版 YAML パーサー移植のベースです。

<a id="license"></a>

## ライセンス

[MIT](LICENSE-MIT) または [Apache-2.0](LICENSE-APACHE) のいずれかを選択して利用できます。
