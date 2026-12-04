# Architecture

## Crates (dependencies point downwards only)
```
oxyaml (bin)                 language server (default, --stdio) and the `oxyaml check` CLI
  └─ oxyaml_server           LSP main loop, scheduler, session state, capability negotiation, panic isolation
       └─ oxyaml_ide         features: diagnostics, completion, hover, symbols, folding, selection,
            │                links, anchors, rename, formatting, on-type, code actions, code lens
            └─ oxyaml_resolver    schema association + loading (HTTP, disk cache, catalogs, k8s/CRD);
                 │                implements SchemaLoader; the only crate with network or disk I/O
                 └─ oxyaml_schema JSON Schema model, $ref resolution through SchemaLoader, validator, SchemaMatch
                      └─ oxyaml_syntax  YAML parse → lossless tree with byte ranges; multi-document; LineIndex

oxyaml_settings              lowest crate: Settings (yaml.*, http.*, [yaml]/editor) and .oxyaml.toml parsing;
                             used by oxyaml_resolver, oxyaml_ide, oxyaml_server and the oxyaml binary
xtask                        repo automation: ci, lint, done, corpus, parity-baseline
crates/oxyaml_benchmark      gungraun instruction-count benchmarks
fuzz/                        cargo-fuzz targets, outside the workspace
```
This graph is the target. A crate declares a dependency on another only once its code uses it.
`oxyaml_syntax` and `oxyaml_schema` never do I/O.

## Server model
- `lsp-server` + `gen-lsp-types`, no async runtime. One main loop reads messages.
- **Local tasks** (document changes, settings) get exclusive `&mut` access to the session and run
  on the main thread. **Background tasks** (diagnostics, completion, hover, …) run on a thread pool
  with an immutable snapshot; documents are `Arc`ed so snapshots are cheap.
- Every request and notification handler runs inside `catch_unwind`; a panic is logged and the
  request is answered with `InternalError`. Release builds therefore keep `panic = "unwind"`.
- Stale work is cancelled: a newer document version cancels pending diagnostics for the old one;
  `$/cancelRequest` is honoured.
- Diagnostics are pushed (`publishDiagnostics`); pull diagnostics when the client supports them
  (docs/DIFFERENCES.md).
- Incremental text sync. A single ranged change within a verifiably isolated YAML document reparses
  that document and shifts following ranges. Other changes reparse the stream (budgets: docs/benchmarks.md).
- Logging: `tracing`, written to stderr and `window/logMessage`; level from the `OXYAML_LOG` env variable.

## Caching
- Parsed tree per (document, version). Schema workers share one compiled `Arc` per `SchemaId` in the current
  configuration. Cache keys also include generated content for combined schemas. `oxyaml check` shares one schema
  service and its loaded source content across the batch. Failed outcomes are eligible for retry after five seconds.
- Each open file keeps schema problems from its previous validation, indexed by YAML document text,
  resolved schema identity and validation context. Cached byte ranges are relative to the YAML document.
  Replay includes the shared validator's schema metadata and work budget.
- Consecutive versions can reuse style and anchor diagnostics for the same parsed tree, line origin,
  position encoding and style settings. Schema resolution matches file patterns once per pass.
- The OS cache directory stores URL-tagged entries for remote schemas, their references and meta-schemas, and the
  catalog. `oxyaml check` uses an entry if its modification time is less than one hour old. LSP fetches from the
  network when loading a schema or catalog. Both use a matching cached entry if a fetch fails, and only a successful
  fetch refreshes the entry's modification time.

## Domain concepts (one home each)
| Concept | Type | Home |
|---|---|---|
| byte offset / range | `TextSize`, `TextRange` (`text-size`) | oxyaml_syntax |
| line/column and UTF-8/UTF-16 position conversion | `LineIndex`, `LineCol`, `ColumnUnit` (own code: yls breaks lines at `\n`, `\r\n` and lone `\r`) | oxyaml_syntax (used at the server edge and by CLI output) |
| document identity | `Url` (`url::Url`, which is `gen_lsp_types::Uri` through its `url` feature) | everywhere |
| workspace paths for resolving schema URIs | `Workspace`, `Folder` | oxyaml_resolver::paths |
| one YAML document in a file | `YamlDocument` | oxyaml_syntax |
| tree node | `Node` = Mapping / Sequence / Scalar / Alias, with range, tag, anchor | oxyaml_syntax |
| formatter AST and positions | `formatting::ast::Ast`, `NodeKind`, `Point` (yaml-unist-parser 3.2.1, with UTF-16 and byte offsets) | oxyaml_ide |
| document as the features read it (text, `LineIndex`, `ColumnUnit`) | `Document` | oxyaml_ide::doc_text |
| formatting document IR | `Doc` (Prettier builders and layout) | oxyaml_ide::formatting::doc |
| span of a document in the negotiated encoding | `Range` (`LineCol` start/end) | oxyaml_ide::doc_text |
| folding range | `FoldingRange` (structural positions or marker lines) | oxyaml_ide::folding |
| text replacement in a document | `TextEdit` (`Range` and replacement text) | oxyaml_ide::doc_text |
| editor command attached to an action or lens | `Command` and the registered command names | oxyaml_ide::commands |
| cursor schema context (options, document schema, matches) | `CursorOptions`, `DocumentSchema`, `SchemaMatches` | oxyaml_ide::cursor |
| JS primitive (`String(v)`, truthiness) of a key or scalar | `JsValue` | oxyaml_syntax |
| texts yls adds itself (not composer errors) | functions and constants of `messages` | oxyaml_ide::messages (composer texts: oxyaml_syntax `errors.rs`) |
| path inside a document | `KeyPath` (also renders as JSON Pointer) | oxyaml_syntax |
| scalar value as JSON | `ScalarValue` (null/bool/int/float/string per YAML 1.1 or 1.2 core schema) | oxyaml_syntax |
| schema identity | `SchemaId` (normalized URL) | oxyaml_schema |
| schema URI as reported by yls | `SchemaUri` (a `SchemaId` with its original spelling when different) | oxyaml_resolver::paths |
| compiled schema | `Schema` (+ `SchemaRef`) | oxyaml_schema |
| loading a schema by id | trait `SchemaLoader` (`load` uses cacheable content; `load_uncached` follows direct yls `loadSchema` calls) | defined in oxyaml_schema, implemented in oxyaml_resolver |
| schemas applicable to a node | `SchemaMatch` | oxyaml_schema |
| validation problem | `Problem` {range, code, severity, message, source schema} | oxyaml_schema |
| association result and origin | `Association`, `Source` | oxyaml_resolver::association |
| file pattern registration | `Registration` (schema URI, globs and `Priority`) | oxyaml_resolver::association |
| client schema registration | `ClientAssociation` (registration and optional inline schema) | oxyaml_resolver::sources |
| SchemaStore catalog entry | `CatalogEntry` (registration, compiled globs and metadata) | oxyaml_resolver::sources |
| Kubernetes schema lookup | `CrdCatalog` (substitutes a built-in or CRD schema by group, version and kind) | oxyaml_resolver::kubernetes |
| network schema and catalog content | `Http` (proxy, OS trust store and disk cache, configured by `HttpSettings`) | oxyaml_resolver::http |
| client schema provider | `CustomSchemaProvider` (`custom/schema/request`) and `ContentClient` (`custom/schema/content`, `vscode/content`) | oxyaml_resolver |
| schema picker metadata | `SchemaDescription` (title, description, versions, catalog origin) | oxyaml_resolver::service |
| schema modification action | `SchemaAction` (add, delete, delete all) | oxyaml_server::schema_protocol |
| modified schema content | `Loader`'s in-memory override for `json/schema/modify`, cleared when settings rebuild the schema service | oxyaml_resolver |
| settings | `Settings` for `yaml.*`, `http.*`, `[yaml]`/`editor`, including opt-in [extensions](DIFFERENCES.md). Also read from `.oxyaml.toml`. | oxyaml_settings |

## Dependencies
The single home of external dependency choices. Add a row before adding a dependency.

| Crate | Version | Why | Alternative considered |
|---|---|---|---|
| `lsp-server` | 0.10 | sync LSP transport used by rust-analyzer and ruff | `tower-lsp-server` (async, less control over ordering), `async-lsp` |
| `gen-lsp-types` | 0.11 | types generated from the official LSP 3.18 metamodel, used by ruff | `lsp-types` (no release since 2024-06) |
| `serde` | 1, feature `derive` | `Serialize` for `Settings` (snapshots, test requests) and `Deserialize` for protocol and configuration input | hand-written impls |
| `serde_json` | 1, feature `preserve_order` | JSON values for LSP messages, settings sections and the test client; `lsp-server`, `gen-lsp-types` and the standalone Zed extension use it. `preserve_order` keeps the key order of `yaml.schemas`, which decides schema priority as in yls | none (already required by `lsp-server`) |
| `toml` | 1.2, feature `preserve_order` | reads `.oxyaml.toml` and retains `yaml.schemas` registration order | `toml_edit` (CLI only reads configuration) |
| `thiserror` | 2 | error enums in library crates | hand-written `Display`/`Error` impls |
| `libc` | 0.2 | Unix `O_NONBLOCK` keeps a schema open from blocking if the file is replaced with a FIFO; Linux glibc `mallopt(M_ARENA_MAX, 1)` keeps server worker threads from retaining per-thread arenas | a metadata check alone leaves a race before open |
| `anyhow` | 1 | error context in the `oxyaml` binary only (never in libraries) | `Box<dyn Error>` |
| `crossbeam-channel` | 0.5 | channels of `lsp-server` and the scheduler | `std::sync::mpsc` |
| `url` | 2 (through `gen-lsp-types` feature `url`) | `Url` as the document identity instead of a bare string; oxyaml_schema resolves `$ref`/`$id` with it because yls uses WHATWG `new URL(ref, base)` | `fluent-uri`, plain `String` |
| `foldhash` | 0.2 | fast randomly seeded hasher for the validator's per-node key sets and the schema arena maps (SipHash was 17% of a warm big-file open; already a dependency of `hashbrown`) | `std` SipHash (measured slower), `ahash` |
| `indexmap` | 2 | insertion-ordered object maps of the schema arena (JS object key order; already required by `serde_json` `preserve_order`) | `Vec` of pairs (quadratic on big `properties`) |
| `bumpalo` | 3.20 | arena for the CST: building it does no per-node malloc and dropping it is free | hand-written index-based flat token buffer |
| `text-size` | 1.1.1 | `TextSize`/`TextRange` byte offsets | own newtypes |
| YAML parser | own port of eemeli/yaml 2.8.3 | oracle-identical errors, messages and CST; chosen over the alternatives on error parity and speed | `saphyr-parser`, `biome_yaml_parser`, `rlsp-yaml-parser`, `yaml_parser` (measured, rejected) |
| `pretty_yaml` | 0.6 | formatter candidate, measured against the oracle | own printer over our tree |
| `fancy-regex` | 0.20 | JSON Schema `pattern`/`patternProperties` are JS regexes; SchemaStore uses lookaround and backreferences, which `regex` lacks | `regex` (no lookaround), `regress` (JS semantics, far fewer users) |
| `icu_collator` | 2 (compiled data) | `yaml.keyOrdering` compares keys with JS `String.prototype.localeCompare` (ICU root/en collation: case/accent weights, punctuation before digits before letters) | `str::cmp` (byte order disagrees on case and punctuation), `rust_icu` (requires system libicu) |
| `ureq` | 3, feature `platform-verifier` | blocking HTTP; OS trust store works behind TLS-inspecting corporate proxies | `reqwest` (pulls tokio) |
| `etcetera` | 0.11 | OS cache dir (as ruff) | `dirs` |
| `tracing`, `tracing-subscriber` | 0.1, 0.3 (feature `env-filter`) | logging to stderr and `window/logMessage`; `env-filter` gives `OXYAML_LOG` the `RUST_LOG` syntax | `log` + `env_logger` |
| `clap` | 4 | CLI parsing | `lexopt` |
| `ignore`, `rayon` | 0.4, 1 | gitignore-aware walking and parallel checks in `oxyaml check` | `walkdir` + threads |
| `serde-sarif` | rejected (hand-written serde types) | evaluated: `0.8.0` (2025-05-09, 3,384,100 downloads / 769,962 recent on crates.io) is >18 months old and runs `schemafy_lib`/`syn`/`prettyplease` build-time codegen plus `strum`/`typed-builder` for types only needed in `oxyaml check --format sarif` | small hand-written `serde` structs in `src/sarif.rs`, validated against `sarif-2.1.0.json` in tests |
| `insta` | 1.49 | snapshot tests | `expect-test` |
| `gungraun` | 0.20 | instruction-count benchmarks, stable on CI (Linux); needs valgrind and the `gungraun-runner` binary of the same version | `criterion` (wall time, noisy on CI) |
| `cargo-fuzz` | tool, nightly | fuzz targets in `fuzz/` | `afl.rs` |
| `cargo-dist` | 0.34 | release binaries, installers, checksums | hand-written release workflow |
| `maturin` | 1.16 | PyPI wheel with `bindings = "bin"` | none |
| `zed_extension_api` | 0.7 | Zed's Rust API for language server discovery, downloads and settings, used only in `editors/zed` | none |
| `lzma-rs`, `tar` | 0.3, 0.4 | Extract the binary from cargo-dist `.tar.xz` releases in the Zed extension's WASM sandbox | native `xz` subprocess (adds an executable dependency) |

## Repository tooling
- Toolchain: pinned in `rust-toolchain.toml` (also `rust-version` in `Cargo.toml`); bumped by a deliberate PR.
  Build profiles and their use: comments in `Cargo.toml`.
- CI: `cargo xtask ci` on Linux (x86-64 and arm64), macOS and Windows, plus cargo-deny and typos jobs; actions pinned by SHA.
  Fuzzing runs as a scheduled Linux job. Dependabot updates cargo and actions only; the
  oracle pin moves only by a deliberate change and re-recording.
- `tools/oracle`: pinned yls with a committed lockfile (`npm ci --prefix tools/oracle`).
- `tools/parity`: Node harness, because it must run yls. Record mode runs both servers; replay
  mode compares oxyaml against recorded oracle output, so it needs Node but not yls. Regressions are
  checked against `tools/parity/baseline.json`.
- `tools/corpus`: committed manifest with pinned commit SHAs, a small committed smoke set
  (`tools/corpus/smoke`) and the hand-written `broken/` and `unicode/` sets and `yls-tests/` (inputs harvested from yls's own tests by `tools/corpus/harvest-yls-tests.mjs`) and `yls-schema-tests/` (schema validation cases from yls's tests run against the oracle, with the oracle's diagnostics as expectations: `tools/corpus/harvest-yls-schema-tests.mjs`). Full data is fetched
  into `tools/corpus/data/` by `cargo xtask corpus`; CI caches it by manifest hash.
- `tools/bench`: `gen.mjs` inputs and the `drive.mjs` LSP timing client (usage: `tools/bench/README.md`).
- Release: `cargo-dist` 0.34 (`dist-workspace.toml`, `.github/workflows/release.yml` with `allow-dirty = ["ci"]` for SHA-pinned actions and `workflow_dispatch` plan runs); verify with `dist plan` and `dist build --target=<triple> --artifacts=local`.
- PyPI: `pyproject.toml` packages the `oxyaml` binary with maturin using the `dist` profile. The release workflow builds wheels for the cargo-dist targets and publishes through PyPI Trusted Publishing on tag pushes.
