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

**Un servidor de lenguaje YAML rápido y un verificador de línea de comandos, escritos en Rust.**

oxyaml valida YAML con JSON Schema mientras editas y ejecuta las mismas comprobaciones en CI. Es un
reemplazo directo de yaml-language-server (el motor de la extensión YAML de Red Hat): mismos
ajustes, mismos esquemas, sin Node.js, y hasta 400× más rápido al editar con 15× menos memoria en archivos grandes.

<img alt="oxyaml check encuentra una clave runs-on mal escrita, un tipo incorrecto y un error de sintaxis YAML" src="docs/assets/check-demo.png" width="760">

[Sitio web](https://oxyaml.velixsoft.net)

<a id="benchmarks"></a>
## Benchmarks

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/benchmark-dark.svg">
  <img alt="De la edición a los diagnósticos: oxyaml 2.6 ms, yaml-language-server 1,040 ms. De abrir a los diagnósticos: oxyaml 103 ms, yaml-language-server 1,064 ms. Memoria máxima: oxyaml 91.4 MB, yaml-language-server 1,345 MB." src="docs/assets/benchmark-light.svg">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/benchmark-table-dark.png">
  <img alt="oxyaml frente a yaml-language-server. Archivo grande (50,000 líneas): edición 2.6 ms frente a 1,040 ms (400x más rápido), apertura 103 ms frente a 1,064 ms, autocompletado 1 ms frente a 81.1 ms, memoria máxima 91.4 MB frente a 1,345 MB. Archivo pequeño (500 líneas): edición 0.3 ms frente a 214 ms, arranque 2.6 ms frente a 230 ms, memoria máxima 16.6 MB frente a 123 MB." src="docs/assets/benchmark-table-light.png">
</picture>

Medido en un runner de GitHub Actions, mediana de 5 sesiones. Cómo reproducirlo: [docs/benchmarks.md](docs/benchmarks.md).

## Características

- Valida YAML 1.1 y 1.2 con JSON Schema, SchemaStore y esquemas de Kubernetes, incluidas las definiciones de recursos personalizados (CRD).
- Autocompletado y hover basados en el esquema, formateo de documentos, sangría mientras escribes y acciones de código.
- Navega con símbolos de documento, plegado y enlaces. Renombra anclas y sus alias a la vez.
- Conserva tus ajustes de yaml-language-server y los modelines de esquema. El binario nativo funciona sin Node.js.
- Verifica archivos y directorios con `oxyaml check` y obtén los diagnósticos como texto, JSON o SARIF.
- Limita la expansión de alias y el trabajo de validación de esquemas al procesar YAML y esquemas hostiles.

## Instalación

Hay binarios precompilados para Linux, macOS y Windows en x86-64 y ARM64.

| Método | Comando o descarga |
| --- | --- |
| <img src="docs/assets/icons/terminal.svg" height="16" alt=""> Shell (Linux y macOS) | `curl -fsSL https://github.com/marwanvx/oxyaml/releases/latest/download/oxyaml-installer.sh \| sh` |
| <img src="docs/assets/icons/terminal.svg" height="16" alt=""> PowerShell (Windows) | `irm https://github.com/marwanvx/oxyaml/releases/latest/download/oxyaml-installer.ps1 \| iex` |
| <img src="docs/assets/icons/homebrew.svg" height="16" alt=""> Homebrew | `brew install marwanvx/tap/oxyaml` |
| <img src="docs/assets/icons/npm.svg" height="16" alt=""> npm | `npm install -g @marwanvx/oxyaml` instala el comando `oxyaml`. |
| <img src="docs/assets/icons/pypi.svg" height="16" alt=""> PyPI | `pip install oxyaml` o `pipx install oxyaml`. Ejecútalo con `uvx oxyaml check`. |
| <img src="docs/assets/icons/docker.svg" height="16" alt=""> Docker | `docker run --rm -v "$PWD:/work" ghcr.io/marwanvx/oxyaml check .` |
| <img src="docs/assets/icons/winget.png" height="16" alt=""> WinGet | `marwanvx.oxyaml` está pendiente de revisión ([envío del paquete](https://github.com/microsoft/winget-pkgs/pull/497442)). Mientras tanto, usa el instalador de PowerShell. |
| <img src="docs/assets/icons/rust.svg" height="16" alt=""> Cargo | `cargo install --locked oxyaml` (o `cargo binstall oxyaml` para el binario precompilado). |
| <img src="docs/assets/icons/download.svg" height="16" alt=""> Archivos&nbsp;precompilados | Descarga el archivo para tu plataforma desde [GitHub Releases](https://github.com/marwanvx/oxyaml/releases). |

## Configuración del editor

| Editor o asistente de programación | Configuración |
| --- | --- |
| <img src="docs/assets/icons/vscode.svg" height="16" alt=""> [VS Code](editors/vscode/README.md) | Instala [oxyaml desde el VS Code Marketplace](https://marketplace.visualstudio.com/items?itemName=marwanvx.oxyaml). La extensión incluye el binario. |
| <img src="docs/assets/icons/cursor.svg" height="16" alt=""> Cursor<br><img src="docs/assets/icons/vscodium.svg" height="16" alt=""> VSCodium<br><img src="docs/assets/icons/windsurf.svg" height="16" alt=""> Windsurf | Instala la extensión desde [Open VSX](https://open-vsx.org/extension/marwanvx/oxyaml). |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/icons/zed-dark.svg"><img src="docs/assets/icons/zed.svg" height="16" alt=""></picture> Zed | Ficha en la tienda próximamente. [Instala la extensión de desarrollo](editors/zed/README.md#local-development). |
| <img src="docs/assets/icons/neovim.svg" height="16" alt=""> Neovim | Sigue la guía de [Neovim](docs/editors/neovim.md). |
| <img src="docs/assets/icons/helix.svg" height="16" alt=""> Helix | Sigue la guía de [Helix](docs/editors/helix.md). |
| <img src="docs/assets/icons/sublime-text.svg" height="16" alt=""> Sublime Text | Sigue la guía de [Sublime Text](docs/editors/sublime.md). |
| <img src="docs/assets/icons/emacs.svg" height="16" alt=""> Emacs | Sigue la guía de [Emacs](docs/editors/emacs.md). |
| <img src="docs/assets/icons/claude-code.svg" height="16" alt=""> Claude Code | Instala el [plugin `oxyaml-lsp`](editors/claude-code/README.md#install). |

Si ya usas yaml-language-server, cambia el comando del servidor de tu editor a `oxyaml --stdio`
y conserva tus ajustes `yaml.*` y los modelines de esquema. En VS Code, usa el aviso de la extensión
para desactivar Red Hat YAML en el espacio de trabajo y cambiar el formateador YAML predeterminado si lo
configuraste explícitamente. Consulta las [diferencias de comportamiento](docs/DIFFERENCES.md) y
[Integradores de editores: extensiones LSP](docs/lsp-extensions.md).

## Línea de comandos

### Uso

Ejecuta `oxyaml check [PATH...]` para validar archivos o directorios. Sin rutas, revisa el
directorio actual. Para ver todas las opciones, ejecuta `oxyaml check --help`.

```sh
oxyaml check .
```

El verificador usa el `.oxyaml.toml` más cercano en el directorio actual o en sus padres. Pasa
`--config <FILE>` para elegir un archivo explícitamente.

### Códigos de salida

| Código de salida | Significado |
| --- | --- |
| `0` | Sin errores. Las advertencias por sí solas no fallan. |
| `1` | Errores de validación o fallo de la comprobación, como una entrada ilegible o una configuración no válida. |
| `2` | Argumentos de línea de comandos no válidos para `check`. |

### Formatos de salida

El formato de salida predeterminado es `text`. Usa `--format` para elegir JSON o SARIF.

```sh
oxyaml check --format json .github/workflows
oxyaml check --format sarif . > oxyaml.sarif
```

## CI

### GitHub Actions

Añade este workflow para comprobar el YAML de tu repositorio en cada push y pull request. En los runners
compatibles, la acción etiquetada por versión descarga y verifica un binario precompilado. Consulta las [entradas de la acción](action.yml).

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

Añade el hook a `.pre-commit-config.yaml` y ejecuta `pre-commit install`. El hook instala la
wheel precompilada de PyPI, así que funciona sin una toolchain de Rust.

```yaml
repos:
  - repo: https://github.com/marwanvx/oxyaml-pre-commit
    rev: v1.2.0
    hooks:
      - id: oxyaml-check
```

Ejecuta `pre-commit autoupdate` para obtener nuevas versiones.

### GitLab CI

Usa la imagen de contenedor con un entrypoint vacío:

```yaml
yaml:
  image:
    name: ghcr.io/marwanvx/oxyaml
    entrypoint: [""]
  script:
    - oxyaml check .
```

## Configuración

oxyaml acepta los mismos ajustes `yaml.*` que yaml-language-server, incluidos `yaml.schemas`
para asociar archivos y `yaml.format.*` para el formateo. Para la CLI, usa secciones TOML como
`[yaml]` y `[yaml.schemas]` en `.oxyaml.toml`. Consulta la [referencia de ajustes](editors/vscode/README.md#settings).

## Hoja de ruta

Los [issues de la hoja de ruta](https://github.com/marwanvx/oxyaml/issues?q=label%3Aroadmap) incluyen reglas de yamllint,
plantillas de Helm, esquemas de Kubernetes sin configuración, expresiones de GitHub Actions, navegación
de `$ref` entre archivos, inlay hints y tokens semánticos, APIs para Python y Node, un playground web,
`oxyaml check --fix`, `oxyaml schema infer` y un servidor MCP.

## Contribuir

Consulta la [guía de contribución](CONTRIBUTING.md) para saber cómo reportar errores y enviar cambios. Para
reportes de seguridad, consulta la [política de seguridad](SECURITY.md).

## Apoyo

Si oxyaml te ahorra tiempo, [dale una estrella al repositorio](https://github.com/marwanvx/oxyaml) o invítame a un café:

[![Support me on Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/W4Y52BT776)

## Agradecimientos

- [yaml-language-server](https://github.com/redhat-developer/yaml-language-server) es la referencia del comportamiento de oxyaml en el editor y el oráculo de las pruebas de paridad.
- [eemeli/yaml](https://github.com/eemeli/yaml) es la base del port del parser YAML a Rust.

<a id="license"></a>
## Licencia

Con licencia [MIT](LICENSE-MIT) o [Apache-2.0](LICENSE-APACHE), a tu elección.
