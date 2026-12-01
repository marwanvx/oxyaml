# Architecture

## Crates (dependencies point downwards only)
```
oxyaml (bin)            CLI: server (--stdio), check
  └─ oxyaml_server      LSP loop, scheduler, session state, settings, capability negotiation
       └─ oxyaml_ide    features: diagnostics, completion, hover, symbols, folding, selection,
            │            links, anchors, rename, formatting, on-type, code actions, code lens
            ├─ oxyaml_store   schema association + loading (HTTP, disk cache, catalogs, k8s/CRD)
            │    └─ oxyaml_schema
            ├─ oxyaml_schema  JSON Schema model, $ref resolution, validator, "matching schemas"
            │    └─ oxyaml_syntax
            └─ oxyaml_syntax  YAML parse → lossless tree with byte ranges; multi-document
```
`oxyaml_syntax` and `oxyaml_schema` never do I/O. Only `oxyaml_store` touches the network and disk.

## Server model (same pattern as ruff_server / ty_server / rust-analyzer)
- `lsp-server` + `lsp-types`, no async runtime. One main loop reads messages.
- **Local tasks** (document changes, settings) get exclusive `&mut` access to the session and run
  on the main thread. **Background tasks** (diagnostics, completion, hover, …) run on a thread pool
  with an immutable snapshot; documents are `Arc`ed so snapshots are cheap.
- Stale work is cancelled: a newer document version cancels pending diagnostics for the old one;
  `$/cancelRequest` is honoured.
- Diagnostics: push (`publishDiagnostics`) by default like yls; pull (`textDocument/diagnostic`)
  when the client supports it.
- Incremental text sync; each version is reparsed in full (budget: 50k lines ≤ 20 ms). Only move to
  incremental parsing if the bench says so.

## Caching
- Parsed tree per (document, version). Schema compiled once per `SchemaId` and shared as `Arc`.
- Remote schemas cached on disk in the OS cache dir with ETag/Last-Modified revalidation; a bundled
  catalog snapshot makes first start work offline.

## Domain concepts (one home each)
| Concept | Type | Home |
|---|---|---|
| byte offset / range | `TextSize`, `TextRange` (`text-size`) | oxyaml_syntax |
| LSP position conversion (UTF-16) | `LineIndex` (`line-index`) | oxyaml_server edge only |
| document identity | `Url` | everywhere |
| one YAML document in a file | `YamlDocument` | oxyaml_syntax |
| tree node | `Node` = Mapping / Sequence / Scalar / Alias, with range, tag, anchor | oxyaml_syntax |
| path inside a document | `KeyPath` (also renders as JSON Pointer) | oxyaml_syntax |
| scalar value as JSON | `ScalarValue` (null/bool/int/float/string per YAML 1.1 or 1.2 core schema) | oxyaml_syntax |
| schema identity | `SchemaId` (normalized URL) | oxyaml_schema |
| compiled schema | `Schema` (+ `SchemaRef`) | oxyaml_schema |
| schemas applicable to a node | `SchemaMatch` | oxyaml_schema |
| validation problem | `Problem` {range, code, severity, message, source schema} | oxyaml_schema |
| association result | `Association` {schema ids, source: setting/modeline/inline/store/k8s/crd} | oxyaml_store |
| settings | `Settings` mirroring `yaml.*` 1:1 | oxyaml_server |

## Tooling
- `tools/oracle`: pinned yls. `tools/parity`: differential harness (M0). `tools/corpus`: fetch
  script + manifest (data not committed). `tools/bench`: LSP timing client.
- Fuzzing with `cargo-fuzz` targets in `fuzz/` from M1.
