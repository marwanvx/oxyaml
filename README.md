# oxyaml

A fast YAML language server written in Rust. Drop-in replacement for
[yaml-language-server](https://github.com/redhat-developer/yaml-language-server): same settings,
same schemas (SchemaStore, Kubernetes, CRDs), same diagnostics, without Node.js.

> **Status: under construction (pre-alpha).** Nothing to install yet. Plan: [docs/PLAN.md](docs/PLAN.md).

## Why
On large files yaml-language-server takes seconds to update diagnostics after each edit and over a
gigabyte of memory. Measured numbers and the commands behind them: [STATUS.md](STATUS.md).
oxyaml's targets: [performance budgets](docs/PLAN.md#performance-budgets).

## Contributing
[CONTRIBUTING.md](CONTRIBUTING.md) · [SECURITY.md](SECURITY.md) · [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) · [CHANGELOG.md](CHANGELOG.md)

## License
MIT OR Apache-2.0.
