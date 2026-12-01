# Parity harness

Sends the same LSP requests to the oracle (yaml-language-server, pinned in tools/oracle) and a candidate
server, normalizes both results and diffs them. "The oracle decides": see CONTRIBUTING.md.

```sh
node tools/parity/run.mjs [--set smoke|broken|unicode|full|all] [--category <name>...] (--record | --replay | --live) [--check] [-- <server command...>]
```

- `--record`: runs the oracle (default command, or the one after `--`) and writes recordings.
- `--replay -- <cmd>`: runs the candidate and compares with the recordings. Needs Node but not yls.
  Refuses if `recorded/meta.json` `oracleVersion` differs from the pinned oracle (re-record then).
- `--live -- <cmd>`: runs the oracle and the candidate side by side, no recordings.
- `--set` (default `smoke`): smoke = tools/corpus/smoke, broken, unicode, full = tools/corpus/data (yaml/yml, no
  yaml-test-suite out.yaml), all = smoke + broken + unicode. Per-file categories run over the set.
- `--check`: compare with `baseline.json` (the candidate's passed/total/percent per set and category); exit 1 and print `REGRESSION ...` if a category's passed count or percent drops, or a category disappears. Without it the exit code is 0.
- `--write-baseline` (replay only): store the current numbers for `--set`; `cargo xtask parity-baseline` does this for `all` with target/debug/oxyaml.

Output: one line per category (`lifecycle: 3/3 = 100.0%`) and a diff report in `tools/parity/out/report.md` (git-ignored).

## Layout
- `categories/<name>.mjs`: default export `{ name, perFile, inputs?, run(ctx, input) }`.
  perFile categories get a ready `ctx.client` (initialized, configured) and an input
  `{ rel, path, uri, text }` per corpus file; others list `inputs` (scenario names) and call `ctx.spawn()`.
  `run` returns a JSON value; the runner normalizes it. Adding a category = adding a file.
- `normalize.mjs`: sortKeys, sortSets (only LSP set-like lists: diagnostics, trigger/commit characters, command ids; all other arrays keep server order), relativizeUris (corpus root), maskServerName (diagnostic `source`).
- `differences.mjs`: allow-list keyed by docs/DIFFERENCES.md entry number; neutralizes an intentional difference on both sides before diffing (1 positionEncoding, 3 serverInfo, 4 capabilities not built yet: oracle-only capabilities are dropped, anything the candidate advertises must equal yls).
- `diff.mjs`: small structural JSON diff.
- Shared client: `tools/lsp/client.mjs` (also used by tools/bench/drive.mjs).
- `recorded/<category>/<relative path under tools/corpus>.json` (lifecycle: `recorded/lifecycle/<scenario>.json`) and
  `recorded/meta.json` `{ oracleVersion, corpusHash, set }`; corpusHash = sha256 over sorted relative paths and contents of the selected files plus tools/corpus/manifest.txt.
