# oxyaml for Zed

Zed extension for [oxyaml](https://github.com/marwanvx/oxyaml), a fast YAML language server and JSON Schema validator.

The extension starts `oxyaml --stdio` using the executable on the worktree's `PATH`. If no executable is found, it downloads the matching asset from the latest stable [oxyaml release](https://github.com/marwanvx/oxyaml/releases) and caches the binary in Zed's extension directory.

Automatic downloads support x86-64 and ARM64 on Linux, macOS and Windows. Linux and macOS use `oxyaml-<target>.tar.xz`. Linux prefers GNU and uses the musl archive if the GNU asset is absent. Windows uses `oxyaml-<target>.zip`.

## Configuration

In Zed's `settings.json`, select `oxyaml` for YAML and move any existing `lsp.yaml-language-server.settings` to `lsp.oxyaml.settings`. This example disables the built-in server and associates a schema with `composer.yaml`.

```json
{
  "languages": {
    "YAML": {
      "language_servers": ["oxyaml", "!yaml-language-server"]
    }
  },
  "lsp": {
    "oxyaml": {
      "settings": {
        "yaml": {
          "keyOrdering": true,
          "format": {
            "singleQuote": true
          },
          "schemas": {
            "https://getcomposer.org/schema.json": ["composer.yaml"]
          }
        }
      }
    }
  }
}
```

## Local development

Run these checks from `editors/zed`.

```sh
rustup target add wasm32-wasip2
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --target wasm32-wasip2 --release
```

In Zed, run **Extensions: Install Dev Extension**, select `editors/zed`, and apply the configuration above. With a locally built `oxyaml` on the worktree's `PATH`, open `composer.yaml` with `name: 42` and check for a schema type diagnostic. Change the value to a string and confirm the diagnostic clears. After a release is available, repeat on a clean profile without `oxyaml` on `PATH` to verify the download and restart Zed to verify reuse of the downloaded binary.
