# Spike: faithful Rust port of eemeli/yaml 2.8.3 lexer + CST parser (M0 task 3.1)

Date 2026-12-01. Standalone cargo workspace (own empty `[workspace]`), git-ignored. Toolchain 1.100.1 from the repo.
No `unsafe`, no dependencies. Source ported: `tools/oracle/node_modules/yaml/dist/parse/{lexer,parser,cst,line-counter}.js`
(v2.8.3). `cst-scalar.js` / `cst-stringify.js` / `cst-visit.js` are not ported: the parser does not use them, and
`cst-scalar`'s `resolveAsScalar` calls the composer's `resolveFlowScalar`/`resolveBlockScalar` (counted in item 4).

Layout: `src/lexer.rs` (Lexer), `src/parser.rs` (Parser, LineCounter), `src/cst.rs` (token/node types, tokenType, iterative Drop),
`src/dump.rs` + `src/main.rs` (JSON dump, bench driver: tooling, not part of the port), `cst-dump.mjs`, `compare.mjs`, `fuzz.mjs`,
`bench-node.mjs`, `bench.sh`, `gen-deep.mjs`.

## 1. Correctness: CST identical to eemeli's

**100.00 % identical: 4,316 of 4,316 files** (`data/` 4,202 files incl. 74 reached through yaml-test-suite `tags/` symlinks,
`broken/` 30, `unicode/` 10; `smoke/` is not in the requested set). 0 mismatches, 0 Rust crashes, 0 oracle exceptions.
Comparison: both sides dump the full CST as JSON (every token, every item, `key: null` vs absent key, `explicitKey`,
`end` arrays, error tokens), eemeli's UTF-16 `offset`s converted to UTF-8 bytes in `cst-dump.mjs`, canonical-key deep equality.
The corpus files include invalid yaml-test-suite inputs and the 30 broken files, so error tokens and error recovery paths are covered.

Differential fuzz (`fuzz.mjs`: random line delete/duplicate/re-indent/tab, truncation, insertion of YAML-significant fragments,
non-ASCII, BOM, CR, CRLF into corpus files): 130,000 mutated inputs in total (seeds 1-4 and 77), 0 diffs and 0 crashes after the fix (110,000 inputs). The first
20,000-input run found the only real porting bug (7 diffs, one cause), fixed:

| Cause | Fix |
|---|---|
| `parseLineStart` tests `isEmpty(this.charAt(1))`; `charAt(1)` is the next UTF-16 *unit*. After a BMP non-ASCII char (2-3 UTF-8 bytes, 1 unit) the byte at pos+1 is a continuation byte, not the next char. | `second_unit()` in lexer.rs (BMP: byte after the whole char; astral: low surrogate, i.e. non-empty) |

Other JS-semantics notes (also in the lexer.rs header): all characters the lexer tests are ASCII and it only stops after ASCII
characters, so byte positions land on char boundaries and give the same token boundaries as UTF-16 positions; the BOM is the only
non-ASCII character it names (1 JS unit = 3 bytes); `substring(a, b)` with `b < a` swaps its arguments (kept in `get_line`);
`qb = buffer.substring(0, -1)` is empty (an unclosed quote never gets the unindent check; kept); `const [ch0, ch1] = peek(2)`
destructures by code point (same decisions bytewise); `lex(source, incomplete)` is ported for complete input only (every
`setNext`/`!this.atEnd` buffering branch is dead there and dropped); upstream calls `this.pushNewline()` without `yield*` in the
directive branch of `parseStream` (a no-op: the newline is emitted by the next stream step), ported as a no-op.
Offsets/indent in tokens: bytes (offset) and spaces (indent).

Robustness found by the spike (the "no panics" rule): a derived `Drop` of a 100,000-level nested tree (`- - - ...`, `[[[...`)
overflowed the 8 MiB stack; fixed with iterative `Drop` impls (1,000,000 levels now parse and drop fine) and `parseBlockStart`
recursion turned into a loop. The parser itself is iterative. `dump.rs` (tooling) is still recursive (and so is
`cst-dump.mjs`, which failed on 20,000 levels in Node). Any recursive consumer (composer, validators) will need a depth guard
regardless of parser choice.

## 2. Speed (release, lto, median of 10 runs, this machine, 8 cores, Node 24.21)

Lexer+parser = full CST for the whole input. Rust figures include the line counter (`onNewLine`) and exclude the tree drop
(shown separately). Node figures are eemeli's `new Lexer().lex()` / `new Parser().parse()` consumed by `for...of`.

| file | Rust lexer | Rust lexer+parser | Rust tree drop | Node lexer | Node lexer+parser | speedup (parse) |
|---|---|---|---|---|---|---|
| small.yaml (11 KB, 499 lines) | 0.09 ms | 0.42 ms | 0.13 ms | 4.4 ms | 14.3 ms (first run 27.9) | ~34x |
| big.yaml (1.16 MB, 49,999 lines) | 8.6 ms | 42 ms (3 other runs 39-41) | 21 ms | 311 ms | 1,221 ms | ~29x |

Peak RSS, big.yaml, one run (`/usr/bin/time -v`): Rust port **54.5 MB**; Node Parser 84.0 MB (empty Node process: 42.7 MB).
Against PLAN.md budgets: "parse only <= 20 ms on big" is **missed ~2x by CST alone** (and the composer is still to come);
peak RSS fits. The cost is allocation, not scanning (lexer alone is 8.6 ms): a Vec<Tok> (Tok = 40 B) per item
start/sep/end plus a Box<Node> per key/value, tree drop adds another 21 ms. A non-faithful CST (arena/flat token buffer,
`u32` offsets, no per-item Vecs) is the obvious route to the budget but would not be a mechanical port any more; not tried.
`perf` is not permitted on this machine, so there is no profile beyond that split.

## 3. Size

| | lines (wc -l) | non-blank |
|---|---|---|
| `src/lexer.rs` | 757 | 725 |
| `src/parser.rs` (incl. line counter) | 1,053 | 1,022 |
| `src/cst.rs` (types, tokenType, iterative Drop) | 292 | 268 |
| **port total** | **2,102** | **2,015** |
| (tooling: dump.rs 168, main.rs ~70) | | |

Upstream JS for the same scope: 1,844 lines (lexer 719, parser 972, cst 112 minus unported parts, line-counter 41). About 1.1x.
Work time for the port plus harness plus fuzz: about 1 hour of agent time, one real bug.

## 4. Estimate: porting the composer (compose/*.js, 1,600 lines)

Scope that has to exist for yls error parity (`doc.errors`/`doc.warnings`, node ranges): compose/*.js 1,600 JS lines
(composer, compose-doc/node/collection/scalar, resolve-props/block-map/block-seq/block-scalar/flow-collection/flow-scalar/end,
util-*) plus its dependencies: doc/directives.js 178 (%YAML/%TAG, BAD_DIRECTIVE), doc/anchors.js 76, errors.js 62, the node
classes (nodes/*.js ~ 800, of which only Scalar/YAMLMap/YAMLSeq/Pair/Alias with ranges are needed; no toJS/visit/Document
mutation API), the core-schema tags (schema/core/{int,float,bool,schema}.js + common/{map,seq,null,string} ~ 250) and
`Document`'s error/warning plumbing (~100 of 337).
- Rust estimate: composer proper **~2,000-2,400 lines**; supporting code **~900-1,300 lines**; total **~3,000-3,700 lines** (1.2-1.4x JS
  because of explicit node types and `Result`-free error callbacks). Effort at this spike's rate (the CST port took ~1 h
  for 1,850 JS lines with a differential harness available): about 4-6 working hours of agent time plus review, if the harness
  (error code + message + range diff against the oracle, same corpus and fuzz) is built first. The error list to verify is the
  yaml package's ErrorCode set (BAD_INDENT, BLOCK_AS_IMPLICIT_KEY, BLOCK_IN_FLOW, DUPLICATE_KEY, MULTILINE_IMPLICIT_KEY,
  MISSING_CHAR, BAD_DQ_ESCAPE, TAG_RESOLVE_FAILED, BAD_ALIAS, ...).
- Error ranges and positions come out of the CST: `onError(offset, code, msg)` takes `token.offset`/`offset + source.length`; after the
  port these are bytes, and every consumer that talks LSP must convert byte -> UTF-16 column (LSP default encoding, and what yls
  gets from `TextDocument.positionAt` on JS strings). A line-start table with a per-line ASCII fast path covers this.
- Things that depend on JS-specific behaviour (all portable, none free):
  1. **UTF-16 arithmetic**: `source.length`, `substr`, `offset - 2` in `resolve-flow-scalar.parseCharCode`, `end - 1` for alias/anchor "ending in :",
     block-scalar indent maths. Bytes work for the ASCII-structure parts; ranges must be converted at the LSP edge.
  2. **Regexes**: `foldLines` in resolve-flow-scalar uses sticky regexes with a lookbehind (`(?<![ \t])`); resolve-block-scalar splits with
     `/\n( *)/`; hex check `/^[0-9a-fA-F]+$/`; plain `''` replace. All hand-codable (~60 lines); the lookbehind needs care.
  3. **Escapes and `String.fromCodePoint`**: `\uD800` yields a lone surrogate in JS (an invalid Rust `char`; needs a lossy or WTF-8-style
     string), and `\U00110000` throws a V8 `RangeError` whose *message text* ("Invalid code point 1114112") ends up in the diagnostic
     via compose-node's catch; reproduce the message by hand.
  4. **Value equality for duplicate keys** (`util-map-includes`): `a.value === b.value` on *resolved* scalar values: `1`, `0x1`, `1.0`, `1e0`
     collide (same JS number), `"1"` vs `1` do not, `.nan` never equals itself, `0` equals `-0`, `~`/`null`/empty all equal, ints above 2^53
     lose precision before comparing (intAsBigInt is off), so the port must resolve core-schema scalars with f64 semantics and match
     JS `parseInt`/`parseFloat` (JS parseInt of long hex/octal digit strings rounds differently from Rust exact parsing: edge case).
  5. **Strictness options and truthiness checks** (`if (key)`, `'indent' in key`, `keyProps.found?.indent`): fine with the CST types here (absent/null/node
     are already distinct in `Key`).
  Nothing in the composer depends on object key order, sorting, Date/timezones, or locale. Custom tags (yls `yaml.customTags`) and YAML 1.1 compat
  (merge keys, `<<`) are extra surface on top of the 3,000-3,700 lines only if the oracle's behaviour for them has to be matched.

## Reproduce
```sh
cd spikes/parser-eemeli-port
cargo build --release
node compare.mjs --list                  # 1. whole corpus: Rust dump vs eemeli dump (writes mismatches.json)
node fuzz.mjs 30000 2                    #    differential fuzz: iterations, seed (default tmp dir /tmp/oxyaml-fuzz)
./bench.sh                               # 2. timings (median of 10) + peak RSS, Rust vs Node
wc -l src/lexer.rs src/parser.rs src/cst.rs   # 3. size
node gen-deep.mjs seq 1000000 /tmp/deep.yaml && ./target/release/cst run /tmp/deep.yaml   # deep nesting, no stack overflow
./target/release/cst dump FILE...        # one JSON CST line per file;  node cst-dump.mjs FILE... prints the oracle's
```
