# syntax-diff

Compares oxyaml's parser output with the oracle library's (eemeli/yaml, pinned in `tools/oracle/package.json`) over the corpus.

```
node tools/syntax-diff/compare.mjs --mode cst --set full            # whole fetched corpus (tools/corpus/data)
node tools/syntax-diff/compare.mjs --mode cst --set all             # smoke + broken + unicode
node tools/syntax-diff/compare.mjs --mode cst --set full --fuzz 20000 [--seed 7]
node tools/syntax-diff/compare.mjs --mode cst --files a.yaml b.yaml
node tools/syntax-diff/compare.mjs --mode doc --set full --version 1.1          # yaml.yamlVersion, both sides
node tools/syntax-diff/compare.mjs --mode doc --set full --custom-tags [JSON]    # yaml.customTags (a JSON array; default: a representative list)
node tools/syntax-diff/compare.mjs --mode doc --files tools/syntax-diff/cases/*.yaml --version 1.1 --custom-tags
```

`--version` and `--custom-tags` apply to mode `doc`; `cases/` holds hand-written files for YAML 1.1 scalars, `%YAML` directives and custom tags (the corpus has few of them).

- Needs `npm ci --prefix tools/oracle`; `--set full` also needs `cargo xtask corpus`. File sets are defined once in `tools/corpus/sets.mjs` (shared with `tools/parity`).
- It builds the cargo example of `oxyaml_syntax` itself (`--no-build` skips that), runs it on batches of 200 files and compares its JSON line per file with the oracle's, key-order independent. Oracle offsets (UTF-16) are converted to UTF-8 bytes.
- `--fuzz N` mutates corpus files under 6 KB of the selected set (line delete/duplicate/re-indent/tab, truncation, YAML-significant fragments, non-ASCII, BOM, CR/CRLF) with a seeded PRNG and compares the mutants.
- Output: `<mode>: <equal>/<total> = <pct>%`; mismatches and crashes go to `tools/syntax-diff/out/` (git-ignored; fuzz inputs in `out/fuzz/`). Exit 1 on any mismatch or crash. A file on which the oracle itself throws is skipped and counted.
- Modes are modules in `modes/` exporting `name`, `example`, `args`, `oracle(text)`. Mode `cst` compares `oxyaml_syntax::cst` (example `dump`, `cst FILE...`) with `new Parser().parse(text)`. Mode `doc` compares `oxyaml_syntax::parse` (example `dump`, `doc FILE...`: errors, warnings, directives, ranges, comments, tags, anchors and resolved scalar values of every document) with yls's own `parse()` (`yamlParser07.js`, which builds the Composer with the options yls uses). A file on which the oracle throws (stack overflow in the JS composer) is skipped. Nesting deeper than `MAX_DEPTH` (500; the oracle overflows between 500 and 1500 levels depending on the shape) is where oxyaml reports `RESOURCE_EXHAUSTION` itself. Modes for the AST are added as further modules.
