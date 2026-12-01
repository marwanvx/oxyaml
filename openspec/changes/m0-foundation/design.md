# Design

## Context
See proposal.md. Architecture, domain concepts and dependency versions: docs/ARCHITECTURE.md. Oracle: yls 2.0.0.

## Goals / Non-Goals
**Goals:** a harness that makes parity a number; a server skeleton every feature plugs into; a parser decision backed by measurements.
**Non-Goals:** YAML features, schemas, release packaging.

## Decisions
1. **LSP framework: `lsp-server` + `gen-lsp-types`, no async.** `lsp-server` is used by rust-analyzer and ruff;
   a sync main loop avoids the ordering races of async LSP frameworks and gives full control over scheduling.
   `gen-lsp-types` is generated from the LSP 3.18 metamodel and maintained. The scheduler has local tasks with
   `&mut Session` and background tasks on a pool with `Arc` snapshots.
2. **Positions:** `LineIndex` (`line-index`) lives in oxyaml_syntax so the server edge and the CLI share it;
   everything inside uses `text-size` byte ranges.
3. **Parser bake-off (task 3).** Candidates: `yaml_parser` 0.3 (rowan lossless CST; its sibling `pretty_yaml` is a
   Prettier-style formatter for M4), `saphyr-parser` 0.4 (event parser with markers), `rlsp-yaml-parser` 0.11
   (streaming, spec-faithful), `biome_yaml_parser` 0.7 (error-tolerant CST, unstable API), and a port of
   eemeli/yaml's lexer and composer (the oracle's own parser). Criteria, in order:
   1. agreement with the oracle's parser (eemeli/yaml) on errors and their ranges over the broken-YAML corpus;
   2. yaml-test-suite pass rate;
   3. parse time and memory on bench big.yaml (parse budget: docs/PLAN.md);
   4. a lossless tree (every node, comment, anchor and tag with a range) for formatting.
   Record the table and the choice here before closing M0.

   **Bake-off results** (2026-12-01; spikes kept on branch `spike/m0-parser-bakeoff`, reproduce commands in its
   `spikes/*/RESULTS.md`). Inputs: 30 `broken/` files, 402 yaml-test-suite cases, 3,551 corpus files; bench
   `big.yaml` (50k lines) and `small.yaml` (500 lines), release builds, median of 10, peak RSS for one big parse.
   "First line" = the first error is on the oracle's first error line; "verdict" = error vs no error agrees.

   | Parser | Broken: first line / verdict | Test-suite verdict | Corpus verdict | big ms | small ms | big RSS MB | Lossless, ranges |
   |---|---|---|---|---|---|---|---|
   | eemeli/yaml 2.8.3 in Node (the oracle) | 30/30 / 30/30 | 399/402 | 100% | 1,712 (full parse); 1,221 (CST) | 25.4; 14.3 (CST) | 211 | CST lossless, ranges |
   | `yaml_parser` 0.3 | 15/30 / 25/30 | 356/402 | 99.9% (1 false, 3 missed) | 195 | 2.2 | 45 | yes, yes |
   | `saphyr-parser` 0.4 | 21/30 / 28/30 | 402/402 | 99.9% (0 false, 2 missed) | 65 (events only) | 0.7 | 4.5 | no comments; anchors and tags without ranges |
   | `rlsp-yaml-parser` 0.11 | 19/30 / 25/30 | 402/402 | 99.8% (2 false, 4 missed) | 33 (events only) | 0.4 | 4.4 | events with spans, no CST |
   | `biome_yaml_parser` 0.7 | 21/30 / 28/30 | 402/402 | 99.9% (1 false, 2 missed) | 112 | 1.2 | 29 | yes, yes; unstable API, 58 downloads |
   | Rust port of eemeli/yaml lexer + CST parser (spike) | CST identical to the oracle's on 4,316/4,316 files (corpus, broken, unicode) and 0 diffs on 110,000 fuzzed mutations | same as oracle | same as oracle | 42 (+21 tree drop) | 0.42 | 55 | CST lossless, byte ranges |

   No third-party candidate reports duplicate keys or matches the oracle's error positions (best 21/30 first-line),
   and none produces the oracle's messages, which are the syntax diagnostics' text. Mapping their errors to yls's
   codes, messages and ranges would be a second parser in all but name.
4. **Parity harness.** Node script (`tools/parity/run.mjs`) sharing its LSP client with tools/bench. For each corpus file
   it opens the file in both servers with identical settings and issues a fixed request plan per category (lifecycle now;
   later diagnostics, completion at deterministically sampled key and value positions, hover at every scalar, symbols,
   folding, selection, formatting). Results are normalized (sorted, URIs relativized, server name in `source`
   neutralized) and compared. Oracle results are recorded to `tools/parity/recorded/<category>/<file>.json` keyed by
   oracle version and corpus hash; replay mode compares against them without running yls. Output: per-category % and a
   diff report; `--record` (or `cargo xtask parity-baseline`) writes `tools/parity/baseline.json`.
5. **Corpus.** A committed manifest pins the commit SHA of each source: SchemaStore (src/test and src/negative_test YAML
   and their schemas), kubernetes/website examples, GitHub workflow and docker-compose files from top repositories,
   ansible/ansible-examples, OpenAPI YAML from APIs.guru, the yls test fixtures and yaml-test-suite. `cargo xtask corpus`
   fetches them into `tools/corpus/data/` (not committed); CI caches that directory by manifest hash. Committed:
   the manifest, a small smoke set (`tools/corpus/smoke`) for PRs, and the hand-written `broken/` and `unicode/` sets.
6. **Benchmarks in M0.** No timing guard in CI: wall-clock time on shared runners is too noisy. `drive.mjs` records the
   startup number in STATUS.md at milestone end. From M1, gungraun instruction counts guard regressions in CI.
7. **Panic isolation.** Every request and notification handler runs in `catch_unwind`; a panic is logged and the request
   gets an `InternalError` response. This needs `panic = "unwind"` in every profile.
8. **Logging.** `tracing` to stderr and `window/logMessage`, level from `OXYAML_LOG`.

## Risks / Trade-offs
- [Oracle nondeterminism, e.g. schema download timing] → harness uses local schema copies and waits for the
  diagnostics of the exact version.
- [Recorded results go stale when yls is bumped] → recordings keyed by oracle version; a bump re-records all.
- [`gen-lsp-types` is younger than `lsp-types`] → it is generated, so gaps are fixed upstream by regenerating; ruff depends on it.
