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

**Rust로 작성한 빠른 YAML 언어 서버이자 커맨드라인 검사기입니다.**

oxyaml은 편집하는 동안 JSON Schema로 YAML을 검증하고, CI에서도 같은 검사를 실행합니다. Red Hat YAML 확장의 엔진인
yaml-language-server를 그대로 대체할 수 있습니다. 설정과 스키마는 같고 Node.js는 필요 없으며, 큰 파일에서
편집은 최대 400배 빠르고 메모리는 15배 적게 사용합니다.

<img alt="oxyaml check가 잘못 쓴 runs-on 키, 잘못된 타입, YAML 구문 오류를 찾아낸 화면" src="docs/assets/check-demo.png" width="760">

[웹사이트](https://oxyaml.velixsoft.net)

## 벤치마크

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/benchmark-dark.svg">
  <img alt="편집에서 진단까지: oxyaml 2.6 ms, yaml-language-server 1,040 ms. 열기에서 진단까지: oxyaml 103 ms, yaml-language-server 1,064 ms. 최대 메모리: oxyaml 91.4 MB, yaml-language-server 1,345 MB." src="docs/assets/benchmark-light.svg">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/benchmark-table-dark.png">
  <img alt="oxyaml과 yaml-language-server 비교. 큰 파일(50,000줄): 편집 2.6 ms 대 1,040 ms(400배 빠름), 열기 103 ms 대 1,064 ms, 자동 완성 1 ms 대 81.1 ms, 최대 메모리 91.4 MB 대 1,345 MB. 작은 파일(500줄): 편집 0.3 ms 대 214 ms, 시작 2.6 ms 대 230 ms, 최대 메모리 16.6 MB 대 123 MB." src="docs/assets/benchmark-table-light.png">
</picture>

GitHub Actions 러너에서 측정했으며, 5회 세션의 중앙값입니다. 재현 방법: [docs/benchmarks.md](docs/benchmarks.md).

## 주요 기능

- JSON Schema, SchemaStore, Kubernetes 스키마(사용자 정의 리소스 정의(CRD) 포함)로 YAML 1.1과 1.2를 검증합니다.
- 스키마 기반 자동 완성과 호버, 문서 포맷팅, 입력 중 들여쓰기, 코드 액션을 제공합니다.
- 문서 심볼, 접기, 링크로 탐색할 수 있고, 앵커와 해당 별칭 이름을 함께 변경합니다.
- 기존 yaml-language-server 설정과 스키마 모드라인을 그대로 쓸 수 있습니다. 네이티브 바이너리라 Node.js가 필요 없습니다.
- `oxyaml check`로 파일과 디렉터리를 검사하고, 진단 결과를 텍스트, JSON, SARIF로 출력합니다.
- 악의적인 YAML과 스키마를 처리할 때 별칭 확장과 스키마 검증 작업량에 상한을 둡니다.

## 설치

x86-64와 ARM64용 Linux, macOS, Windows prebuilt 바이너리를 제공합니다.

| 방법 | 명령 또는 다운로드 |
| --- | --- |
| <img src="docs/assets/icons/terminal.svg" height="16" alt=""> Shell (Linux, macOS) | `curl -fsSL https://github.com/marwanvx/oxyaml/releases/latest/download/oxyaml-installer.sh \| sh` |
| <img src="docs/assets/icons/terminal.svg" height="16" alt=""> PowerShell (Windows) | `irm https://github.com/marwanvx/oxyaml/releases/latest/download/oxyaml-installer.ps1 \| iex` |
| <img src="docs/assets/icons/homebrew.svg" height="16" alt=""> Homebrew | `brew install marwanvx/tap/oxyaml` |
| <img src="docs/assets/icons/npm.svg" height="16" alt=""> npm | `npm install -g @marwanvx/oxyaml` 로 `oxyaml` 명령을 설치합니다. |
| <img src="docs/assets/icons/pypi.svg" height="16" alt=""> PyPI | `pip install oxyaml` 또는 `pipx install oxyaml`. `uvx oxyaml check`로 실행할 수도 있습니다. |
| <img src="docs/assets/icons/docker.svg" height="16" alt=""> Docker | `docker run --rm -v "$PWD:/work" ghcr.io/marwanvx/oxyaml check .` |
| <img src="docs/assets/icons/winget.png" height="16" alt=""> WinGet | `marwanvx.oxyaml` 는 검토 대기 중입니다([패키지 제출](https://github.com/microsoft/winget-pkgs/pull/497442)). 그 전까지는 PowerShell 설치 스크립트를 사용하세요. |
| <img src="docs/assets/icons/rust.svg" height="16" alt=""> Cargo | `cargo install --locked oxyaml` (prebuilt 바이너리는 `cargo binstall oxyaml`). |
| <img src="docs/assets/icons/download.svg" height="16" alt=""> Prebuilt&nbsp;아카이브 | 사용 중인 플랫폼용 아카이브를 다음에서 내려받으세요: [GitHub Releases](https://github.com/marwanvx/oxyaml/releases). |

## 에디터 설정

| 에디터 또는 코딩 어시스턴트 | 설정 |
| --- | --- |
| <img src="docs/assets/icons/vscode.svg" height="16" alt=""> [VS Code](editors/vscode/README.md) | [VS Code Marketplace에서 oxyaml](https://marketplace.visualstudio.com/items?itemName=marwanvx.oxyaml)을 설치하세요. 확장에 바이너리가 포함되어 있습니다. |
| <img src="docs/assets/icons/cursor.svg" height="16" alt=""> Cursor<br><img src="docs/assets/icons/vscodium.svg" height="16" alt=""> VSCodium<br><img src="docs/assets/icons/windsurf.svg" height="16" alt=""> Windsurf | [Open VSX](https://open-vsx.org/extension/marwanvx/oxyaml)에서 확장을 설치하세요. |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/icons/zed-dark.svg"><img src="docs/assets/icons/zed.svg" height="16" alt=""></picture> Zed | 스토어 등록 예정입니다. [개발용 확장 설치](editors/zed/README.md#local-development). |
| <img src="docs/assets/icons/neovim.svg" height="16" alt=""> Neovim | [Neovim](docs/editors/neovim.md) 가이드를 따라 설정하세요. |
| <img src="docs/assets/icons/helix.svg" height="16" alt=""> Helix | [Helix](docs/editors/helix.md) 가이드를 따라 설정하세요. |
| <img src="docs/assets/icons/sublime-text.svg" height="16" alt=""> Sublime Text | [Sublime Text](docs/editors/sublime.md) 가이드를 따라 설정하세요. |
| <img src="docs/assets/icons/emacs.svg" height="16" alt=""> Emacs | [Emacs](docs/editors/emacs.md) 가이드를 따라 설정하세요. |
| <img src="docs/assets/icons/claude-code.svg" height="16" alt=""> Claude Code | [`oxyaml-lsp` 플러그인](editors/claude-code/README.md#install)을 설치하세요. |

이미 yaml-language-server를 쓰고 있다면 에디터의 서버 명령을 `oxyaml --stdio`로 바꾸고
`yaml.*` 설정과 스키마 모드라인은 그대로 두세요. VS Code에서는 확장이 띄우는 안내에 따라
워크스페이스에서 Red Hat YAML을 비활성화하고, 기본 YAML 포매터를 직접 지정했다면 포매터도 바꾸세요.
[동작 차이](docs/DIFFERENCES.md)와
[에디터 통합 개발자용: LSP 확장](docs/lsp-extensions.md)을 참고하세요.

## 커맨드라인

### 사용법

`oxyaml check [PATH...]`로 파일이나 디렉터리를 검증합니다. 경로를 생략하면 현재 디렉터리를 검사합니다.
모든 옵션은 `oxyaml check --help`로 확인하세요.

```sh
oxyaml check .
```

검사기는 현재 디렉터리나 상위 디렉터리에서 가장 가까운 `.oxyaml.toml`을 사용합니다.
파일을 직접 지정하려면 `--config <FILE>`을 넘기세요.

### 종료 코드

| 종료 코드 | 의미 |
| --- | --- |
| `0` | 오류 없음. 경고만 있으면 통과합니다. |
| `1` | 검증 오류 또는 읽을 수 없는 입력, 잘못된 설정 같은 검사 실패. |
| `2` | `check`에 잘못된 커맨드라인 인자를 전달함. |

### 출력 형식

기본 출력 형식은 `text`입니다. JSON이나 SARIF는 `--format`으로 선택하세요.

```sh
oxyaml check --format json .github/workflows
oxyaml check --format sarif . > oxyaml.sarif
```

## CI

### GitHub Actions

push와 pull request마다 저장소의 YAML을 검사하려면 이 워크플로를 추가하세요. 지원되는 러너에서는
릴리스 태그가 붙은 액션이 prebuilt 바이너리를 내려받아 검증합니다. [액션 입력값](action.yml)을 참고하세요.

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

`.pre-commit-config.yaml`에 훅을 추가하고 `pre-commit install`을 실행하세요. 훅이 prebuilt PyPI wheel을
설치하므로 Rust 툴체인 없이 동작합니다.

```yaml
repos:
  - repo: https://github.com/marwanvx/oxyaml-pre-commit
    rev: v1.2.0
    hooks:
      - id: oxyaml-check
```

새 버전을 받으려면 `pre-commit autoupdate`를 실행하세요.

### GitLab CI

entrypoint를 비운 컨테이너 이미지를 사용하세요.

```yaml
yaml:
  image:
    name: ghcr.io/marwanvx/oxyaml
    entrypoint: [""]
  script:
    - oxyaml check .
```

## 설정

oxyaml은 파일 연결용 `yaml.schemas`, 포맷팅용 `yaml.format.*`를 포함해 yaml-language-server와 같은
`yaml.*` 설정을 지원합니다. CLI에서는 `.oxyaml.toml`의 `[yaml]`, `[yaml.schemas]` 같은 TOML 섹션을 사용하세요.
[설정 레퍼런스](editors/vscode/README.md#settings)를 참고하세요.

## 로드맵

[로드맵 이슈](https://github.com/marwanvx/oxyaml/issues?q=label%3Aroadmap)에서 yamllint 규칙, Helm 템플릿,
설정 없이 쓰는 Kubernetes 스키마, GitHub Actions 표현식, 파일 간 `$ref` 탐색, 인레이 힌트와 시맨틱 토큰,
Python 및 Node API, 웹 플레이그라운드, `oxyaml check --fix`, `oxyaml schema infer`, MCP 서버를 다룹니다.

## 기여하기

버그 제보와 변경 사항 제출 방법은 [기여 가이드](CONTRIBUTING.md)를 참고하세요.
보안 취약점 제보는 [보안 정책](SECURITY.md)을 참고하세요.

## 후원

oxyaml이 시간을 아껴 줬다면 [저장소에 스타](https://github.com/marwanvx/oxyaml)를 누르거나 커피를 사 주세요.

[![Support me on Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/W4Y52BT776)

## 감사의 말

- [yaml-language-server](https://github.com/redhat-developer/yaml-language-server)는 oxyaml 에디터 동작의 기준이자 패리티 테스트의 오라클입니다.
- [eemeli/yaml](https://github.com/eemeli/yaml)는 Rust YAML 파서 포팅의 토대입니다.

<a id="license"></a>

## 라이선스

[MIT](LICENSE-MIT) 또는 [Apache-2.0](LICENSE-APACHE) 중 원하는 라이선스를 선택해 사용할 수 있습니다.
