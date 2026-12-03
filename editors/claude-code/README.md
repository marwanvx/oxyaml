# oxyaml-lsp

YAML language server for Claude Code, providing syntax diagnostics, schema validation (SchemaStore, Kubernetes, CRDs), completion, hover, and formatting via [`oxyaml`](https://github.com/marwanvx/oxyaml) without Node.js.

## Supported Extensions

`.yaml`, `.yml`

## Prerequisites

Install `oxyaml` so it is available on `PATH` (or build from source with `cargo build --release`).

## Local Installation

Add a local marketplace pointing to this plugin directory (or use `--plugin-dir` for a single session):

```sh
claude --plugin-dir ./editors/claude-code
```

To install via a local marketplace directory:

```sh
mkdir -p /tmp/oxyaml-marketplace/.claude-plugin /tmp/oxyaml-marketplace/plugins
cp -r ./editors/claude-code /tmp/oxyaml-marketplace/plugins/oxyaml-lsp
cat > /tmp/oxyaml-marketplace/.claude-plugin/marketplace.json <<'EOF'
{
  "name": "oxyaml-local",
  "description": "Local marketplace for the oxyaml Claude Code plugin",
  "owner": { "name": "marwanvx" },
  "plugins": [
    {
      "name": "oxyaml-lsp",
      "source": "./plugins/oxyaml-lsp",
      "description": "YAML language server (oxyaml)"
    }
  ]
}
EOF
claude plugin marketplace add /tmp/oxyaml-marketplace
claude plugin install oxyaml-lsp@oxyaml-local
```
