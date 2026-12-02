# Parity harness

Sends the same LSP requests to the oracle (yaml-language-server, pinned in tools/oracle) and a candidate
server, normalizes both results and diffs them. "The oracle decides": see CONTRIBUTING.md.

```sh
node tools/parity/run.mjs [--set smoke|broken|unicode|yls|full|all] [--category <name>...] (--record | --replay | --live) [--check] [-- <server command...>]
```

- `--record`: runs the oracle (default command, or the one after `--`) and writes recordings.
- `--replay -- <cmd>`: runs the candidate and compares with the recordings. Needs Node but not yls.
  Refuses if `recorded/meta.json` `oracleVersion` differs from the pinned oracle (re-record then).
- `--live -- <cmd>`: runs the oracle and the candidate side by side, no recordings.
- `--set` (default `smoke`): smoke = tools/corpus/smoke, broken, unicode, yls = tools/corpus/yls-tests (YAML inputs harvested from yls's own test suite, ~650 files), full = tools/corpus/data (yaml/yml, no
  yaml-test-suite out.yaml), all = smoke + broken + unicode + yls. Per-file categories run over the set.
- `syntax-diagnostics` is a derived line of the `diagnostics` category: the same results limited to files with no schema association (no `$schema` modeline, no top-level `$schema` key). It is the M1 gate (docs/PLAN.md); `diagnostics` as a whole is the M2 gate.
- `--check`: compare with `baseline.json` (the candidate's passed/total/percent per set and category); exit 1 and print `REGRESSION ...` if a category's passed count or percent drops, or a category disappears. Without it the exit code is 0.
- `--write-baseline` (replay only): store the current numbers for `--set`; `cargo xtask parity-baseline` does this for `all` with target/debug/oxyaml.

Output: one line per category (`lifecycle: 3/3 = 100.0%`) and a diff report in `tools/parity/out/report.md` (git-ignored).

## Layout
- `categories/<name>.mjs`: default export `{ name, perFile, inputs?, run(ctx, input) }`.
  perFile categories get a ready `ctx.client` (initialized, configured) and an input
  `{ rel, path, uri, text }` per corpus file; others list `inputs` (scenario names) and call `ctx.spawn()`.
  `run` returns a JSON value; the runner normalizes it. Adding a category = adding a file.
- `categories/diagnostics.mjs`: per file, opens the file (languageId yaml, version 1), waits for the push `publishDiagnostics` of that URI (yls sends no version and validates 200 ms after the open), then closes it. Result `{ diagnostics }`, or `{ timeout: true }` (30 s live/record, 10 s replay; never skipped silently). After 2 consecutive timeouts on a replayed or live candidate the remaining files get `{ timeout: true, skipped: true }` at once. The category removes the pull-diagnostics capabilities from the client, so both servers use the push model (DIFFERENCES entry 2 does not apply). Settings: `defaultSettings()` (schema store off, no `yaml.schemas`), so only modeline schemas apply, and those are local corpus files; a log line that mentions http(s) prints a warning. `concurrency: 16` files are in flight on the one server (the optional `concurrency` and `capabilities(caps)` fields of a category module). Recorded for sets `all` and `full`: ~0.6 MB of JSON, ~4000 small files. Recording `full` takes ~80 s, a live yls-vs-yls run ~160 s.
- `categories/schema-diagnostics.mjs` (set full only): the diagnostics `run` over the schemastore `src/test` and `src/negative_test` files, each associated with its `src/schemas/json/<name>.json` through `yaml.schemas` globs (1093 files). Remote `https://json.schemastore.org/` schemas are served offline via `yaml/registerContentRequest` + `vscode/content` (other URLs: JSON-RPC error, counted per host on exit). Category hooks added for it: `accept(rel, set)` limits inputs, `settings(ctx)`, `requestHandlers(ctx)` (the client's `requestHandlers` option), `setup(ctx)`. Record: `--set full --category schema-diagnostics --record` (~25 s).
- `categories/style-diagnostics.mjs`: the diagnostics `run` with `yaml.style.flowMapping`/`flowSequence` "forbid" and `yaml.keyOrdering` on; prints each server's count of style diagnostics on exit, so settings that did not apply show as 0.
- `categories/symbols.mjs`, `folding.mjs`, `selection.mjs` (shared helpers in `structure.mjs`: variant servers, limited requests, digests). Several servers per run, because yls reads capabilities and `yaml.maxItemsComputed` once: `ctx.spawn(settings)` starts extra ones, `ctx.extraClients` are killed by the runner, `ctx.set` names the set. `concurrency: 64` (symbols, folding: the limited runs wait ~2 s for the notification), 16 (selection). Nothing is sorted: symbols, folding ranges and selection chains keep the server's order (order is part of the result).
  - `symbols`: `documentSymbol` as hierarchical (default client) and flat (client without `hierarchicalDocumentSymbolSupport`), each unlimited and with `yaml.maxItemsComputed` 10 (`hierarchicalLimited`, `flatLimited`: `{ result, limitReached }`, `result` is `"same-as-unlimited"` when equal). yls counts the limit per document root, breadth first, and tells the client with `yaml/resultLimitReached` ("<basename>: For performance reasons, document symbols have been limited to 10 items.") 2 s after the request. A file with no document gets `null` (empty file).
  - `folding`: `foldingRange` with the default client (`rangeLimit` 5000, `lineFoldingOnly` true), with `rangeLimit` 5 and `lineFoldingOnly` false (`capsLimit`), and with `maxItemsComputed` 5 (`limited`, with the notification, "folding ranges"). yls limits with `maxItemsComputed || capabilities.rangeLimit` and `maxItemsComputed` is never 0 (0 becomes 5000), so the client's `rangeLimit` never applies and `lineFoldingOnly` is passed but never read: `capsLimit` is always `"same-as-default"`. The server's limit is `maxItemsComputed`.
  - `selection`: one `selectionRange` request per file with positions `(0,0)`, end of file, 5 columns past the end of the last line, up to 20 positions on non-empty lines from a PRNG (mulberry32) seeded with the sha256 of the relative path, and the position between the two UTF-16 units of the first astral character. Result `{ positions, ranges }`.
  - The notification is waited for (4.5 s) only when the unlimited result is bigger than the limit; a candidate that sends it without exceeding the limit is not caught. The notification text has only the basename, so a waiter takes the first unclaimed notification that starts with its file's basename (`client.waitNotification(..., { claim: true })`).
  - Size: results are readable JSON for set `all` (digest string if over 200 kB); for set `full` (~4000 files, hundreds of MB of results) every result is a digest string `n=<items> b=<bytes> sha256=<hex>` of the normalized JSON (machine independent). Recorded all+full: ~17 MB (full ~8 MB), recording full ~7.5 min, a live yls-vs-yls run of full ~15 min.
- `--sample N`: run only N evenly spaced files of the set (timing runs; not with `--record`/`--write-baseline`).
- `--check` ignores categories without a `baseline.json` entry (a new category is not a regression); `--self-test` only mutates baselined categories.
- `normalize.mjs`: sortKeys, sortSets (only LSP set-like lists: diagnostics, trigger/commit characters, command ids; all other arrays keep server order), relativizeUris (corpus root), maskServerName (diagnostic `source`).
- `differences.mjs`: allow-list keyed by docs/DIFFERENCES.md entry number; neutralizes an intentional difference on both sides before diffing (1 positionEncoding, 3 serverInfo, 4 capabilities not built yet: oracle-only capabilities are dropped, anything the candidate advertises must equal yls).
- `diff.mjs`: small structural JSON diff.
- Shared client: `tools/lsp/client.mjs` (also collects server notifications: `client.notifications`, `client.waitNotification`) (also used by tools/bench/drive.mjs).
- `recorded/<category>/<relative path under tools/corpus>.json` (lifecycle: `recorded/lifecycle/<scenario>.json`) and
  `recorded/meta.json` `{ oracleVersion, sets: { <set>: corpusHash } }` (one hash per recorded set; the old `{ corpusHash, set }` form is still read); corpusHash = sha256 over sorted relative paths and contents of the selected files plus tools/corpus/manifest.txt.
