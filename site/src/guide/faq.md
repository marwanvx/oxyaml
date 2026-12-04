# FAQ

## Why Rust?

Rust lets oxyaml ship as a native executable without a Node.js runtime. The [benchmarks](/docs/benchmarks/) show measured latency and memory use with the same inputs for both servers.

## Does it cover everything yaml-language-server does?

The editor settings and schema associations are compatible. See the [documented differences](/docs/differences/) for deliberate changes and limitations.

## Does it run on Windows and ARM?

The project ships native builds for Windows, macOS, and Linux, including ARM64 and x86-64. See [Installation](/docs/installation/) for the available distribution methods.

## How is parity tested?

The project replays the same Language Server Protocol requests against a pinned yaml-language-server and oxyaml, then compares results over a YAML corpus.

## How do I report a bug?

[Open a bug report](https://github.com/marwanvx/oxyaml/issues/new?template=bug.yml) with your oxyaml version, editor, relevant settings, and a minimal YAML file that reproduces the problem.
