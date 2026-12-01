# Design

## Context
See proposal.md. Architecture and domain concepts: docs/ARCHITECTURE.md. Oracle: yls 2.0.0.

## Goals / Non-Goals
**Goals:** a harness that makes parity a number; a server skeleton every feature plugs into; a parser decision backed by measurements.
**Non-Goals:** YAML features, schemas, release packaging.

## Decisions
1. **LSP framework: `lsp-server` 0.10 + `lsp-types` 0.97, no async.** Used by rust-analyzer, ruff and ty; ruff chose it
   over tower-lsp because tower-lsp's scheduler had ordering races and gave less control. Scheduler copies ruff_server's
   model: local tasks with `&mut Session`, background tasks on a pool with `Arc` snapshots.
   Alternatives: tower-lsp-server 0.23 (async, simpler start, less control); async-lsp 0.2.
2. **Positions:** `line-index` 0.1 (rust-analyzer) at the server edge; everything inside uses `text-size` byte ranges.
3. **Parser bake-off (task 3).** Candidates: `yaml_parser` 0.3 (rowan lossless CST; its sibling `pretty_yaml` is a
   Prettier-style formatter we may reuse in M4), `saphyr-parser` 0.4 (event parser with markers, 14.6 M downloads),
   `rlsp-yaml-parser` 0.11 (streaming, spec-faithful), `biome_yaml_parser` 0.7 (error-tolerant CST, unstable API, 58 downloads).
   Criteria, in order: (a) yaml-test-suite pass rate; (b) error recovery: a usable tree and correct error ranges for
   the 30 broken inputs in tools/corpus/broken; (c) ranges for every node, comment, anchor, tag; (d) parse time and
   memory on bench big.yaml (budget 20 ms); (e) maintenance. If none passes (a)+(b), write our own rowan-based parser
   in oxyaml_syntax (estimated 4–5 k lines) and say so in STATUS.md. Record the table and choice here before closing M0.
4. **Parity harness.** Node script (`tools/parity/run.mjs`) reusing tools/bench/drive.mjs framing. For each corpus file
   it opens the file in both servers with identical settings and issues a fixed request plan per category (diagnostics;
   later completion at every key and value position sampled deterministically, hover at every scalar, symbols, folding,
   selection, formatting). Results are normalized (sorted, URIs relativized, server name in `source` neutralized) and
   compared. Oracle results are recorded to `tools/parity/recorded/<category>/<file>.json` keyed by oracle version and
   corpus hash, so CI replays them without running Node when nothing changed. Output: per-category % and a diff report.
5. **Corpus.** `tools/corpus/fetch.sh` pins commits of: SchemaStore (src/test and src/negative_test YAML files and their
   schemas), kubernetes/website examples, a set of GitHub workflow and docker-compose files from top repositories,
   ansible/ansible-examples, OpenAPI YAML from APIs.guru, the yls test fixtures, yaml-test-suite, plus hand-written
   `broken/` and `unicode/` sets. Manifest with file counts in tools/corpus/MANIFEST.md. Data is not committed.
6. **Bench guard in CI:** run drive.mjs on small/big for oxyaml only; fail if a metric is >25% worse than the
   committed baseline in tools/bench/baseline.json (relative guard; absolute budgets are enforced in M5).

## Risks / Trade-offs
- [Oracle nondeterminism, e.g. schema download timing] → harness uses local schema copies and waits for the
  diagnostics of the exact version.
- [Recorded results go stale when yls is bumped] → recordings keyed by oracle version; bump re-records all.
