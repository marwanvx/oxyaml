# oxyaml

A fast YAML language server written in Rust. Drop-in replacement for
[yaml-language-server](https://github.com/redhat-developer/yaml-language-server): same settings,
same schemas (SchemaStore, Kubernetes, CRDs), same diagnostics — without Node.js.

> **Status: under construction (pre-alpha).** Nothing to install yet. Plan: [docs/PLAN.md](docs/PLAN.md).

## Why
On a 50,000-line Kubernetes file, yaml-language-server 2.0.0 takes **2.2 s to update diagnostics
after each edit** and peaks at **1.24 GB** of memory (500 lines: 250 ms per edit, 122 MB).
oxyaml's budgets: ≤ 150 ms and ≤ 150 MB on the big file, ≤ 10 ms and ≤ 20 MB on the small one.
How these numbers were measured: [STATUS.md](STATUS.md), [tools/bench](tools/bench/README.md).

## License
MIT OR Apache-2.0.
