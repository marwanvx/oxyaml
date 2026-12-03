# M5 parse speed checkpoint

**Pause before 4.2 under Decision 5.** On the owner's i7-2600, the current staged eemeli/yaml
port took **125–138 ms to return** and **136–153 ms with teardown** on `big`. At today's
instruction throughput, 20 ms permits about **101M Ir (87 Ir/byte)**. The lexer and CST
parser alone use **221M Ir**. The parts after CST construction use **445M Ir** before
teardown of the returned file. My planning estimate for retaining the current stages
is **about 95 ms to return (85–105 ms)** after the changes below. Meeting 20 ms on this
machine warrants an owner decision about changing the internal architecture while
preserving observable parser behavior. [Decision 5](../../openspec/changes/m5-release/design.md#decisions),
[parse budget](../PLAN.md#performance-budgets).

## Baseline on the owner's machine

2026-12-03, Linux x86-64, Intel Core i7-2600, Rust 1.100.1, Valgrind 3.28.0 and
gungraun-runner 0.20.1. Source `40f5037a`. The generated ASCII fixture is 2,000
Deployments, 49,999 lines and 1,164,446 bytes. Its SHA-256 is
`4c9dcdeacffe2d68668522a5320c687e4f42274f6d7067a8d8caf977ecbe351f`.

```bash
export PATH=/home/marwan/.rustup/toolchains/1.100.1-x86_64-unknown-linux-gnu/bin:$HOME/.local/bin:$HOME/.cargo/bin:$PATH
node tools/bench/gen.mjs
wc -lc tools/bench/results/big.yaml
sha256sum tools/bench/results/big.yaml
taskset -c 0-2,4-6 cargo build --release -p oxyaml_syntax --example dump
for run in 1 2 3; do
  taskset -c 0-2,4-6 target/release/examples/dump run tools/bench/results/big.yaml
done
taskset -c 0-2,4-6 cargo bench -p oxyaml_benchmark
```

| Process | CST build and drop (ms) | Whole parse and drop (ms) | Probe parse to return (ms) | Probe output drop (ms) |
|---|---:|---:|---:|---:|
| 1 | 54.722 | 136.257 | 125.439 | 14.224 |
| 2 | 55.158 | 152.538 | 131.558 | 14.671 |
| 3 | 56.615 | 140.227 | 137.836 | 14.346 |

Each cell is the median of five iterations inside its process. The probe columns
come from three separate processes of the profiling binary below. File reads and
process startup are outside the timers. `dump run` drops both timed results
inside its timers. The bench builds the input during setup and returns the
`ParsedFile` from its measured function. It reported **6,501,251 Ir** on small
and **660,265,670 Ir** on big (567.02 Ir/byte). Big is 1.05% above the historical
653.4M. The observed wall-time ranges overlap the historical parse range and put
CST build and drop just below the earlier range. The newer source and runtime measurement
conditions limit direct comparison. [Historical measurements](../../STATUS.md#open-performance-work-m5),
[bench harness](../../crates/oxyaml_benchmark/benches/parse.rs).

## Callgrind on big

The `profiling` Cargo profile inherits release optimization and ThinLTO and
uses full debug info. The standalone probe below isolates the parse call and
teardown in separate named scopes without instrumenting crate source. `build`
also includes CST destruction and temporary cleanup before the call returns.
The exact count for `build` was 666,072,690 Ir with call contexts on and
666,072,654 with contexts off. This is 0.88% above the release bench and is a
different executable with its own call boundary and allocator state. Valgrind
reported a `brk segment overflow` warning on the full parse runs and completed
all captures. Allocator paths and timing under Valgrind are instrumentation
results. The timing table uses native execution. [Callgrind manual](https://valgrind.org/docs/manual/cl-manual.html).

| Phase | Exclusive phase Ir | Ir/byte | Attribution |
|---|---:|---:|---|
| Lexer | 75,896,487 | 65.18 | Lexer work with parser callbacks charged to the CST parser |
| CST parser | 144,903,749 | 124.44 | Token dispatch, parser states, parser line-start capture and arena-backed CST construction |
| Composer | 316,302,994 | 271.63 | Depth walk, composer including scalar resolution, and document header extraction |
| AST conversion | 128,793,184 | 110.60 | Source index, range and scalar conversion, and AST arena |
| `LineIndex` | 0 | 0.00 | No `LineIndex` is constructed in `parse` |
| Parse housekeeping | 176,276 | 0.15 | Boundary work and cleanup including CST teardown |
| **Parse to return** | **666,072,690** | **572.01** | Sum of rows above |
| Drop returned `ParsedFile` | 61,608,133 | 52.91 | Separate capture of output destruction |
| **Parse and drop** | **727,680,823** | **624.92** | Sum of the two captures |

`parse_with → cst::parser::parse` in the raw call edges
is 220,800,236 Ir (189.62 Ir/byte), exactly lexer plus CST parser. The separate
`cst_build` capture including its wrapper and drop is 220,854,435 Ir, a
difference of 54,199. `parse_with` calls the depth walk for 6,804,936 Ir,
the composer proper for 309,340,200 Ir and header extraction for 157,858 Ir.
The CST uses its own line-start table for yls's line counter. The capture code
accounts for about 1.44M Ir on identifiable parser source lines, with inlined
vector operations also charged to the parser. AST range fixing, which searches
this table, takes 41.35M Ir. The zero above refers to the distinct
`LineIndex` type used by editor features. [Parse pipeline](../../crates/oxyaml_syntax/src/lib.rs),
[line index](../../crates/oxyaml_syntax/src/line_index.rs).

### Top 30 by exclusive Ir, grouped by phase

Rows are ranked by self Ir within a phase and ordered below by phase. Each row
reports self Ir and inclusive Ir in that phase, in millions. Count each collected
instruction once per distinct function on its stack for inclusive Ir, so a
recursive function receives credit once per instruction even when it appears
several times on the stack. For example, the actual inclusive call edge into
`Lexer::parse_next` is 219.25M Ir including the parser callbacks. Its row shows
74.34M lexer Ir. Inclusive rows overlap. Inline work is charged to its machine
function, with source lines available for inspecting the inlined work.

| Rank | Phase | Function | Self (M Ir) | Inclusive (M Ir) |
|---:|---|---|---:|---:|
| 12 | Lexer | `Lexer::parse_plain_scalar` | 19.75 | 19.75 |
| 15 | Lexer | `Lexer::parse_next` | 16.51 | 74.34 |
| 16 | Lexer | `Lexer::get_line` | 15.90 | 15.90 |
| 21 | Lexer | `Lexer::push_indicators` | 12.18 | 12.18 |
| 7 | CST parser | `Parser::step` | 26.32 | 118.30 |
| 8 | CST parser | `Parser::block_map` | 23.23 | 44.82 |
| 13 | CST parser | `Parser::next` | 19.16 | 144.90 |
| 14 | CST parser | `Parser::flow_collection` | 16.89 | 34.31 |
| 20 | CST parser | `Parser::pop` | 13.56 | 15.26 |
| 22 | CST parser | `bumpalo RawVec<Tok>::reserve_internal_or_panic` | 10.51 | 17.49 |
| 28 | CST parser | `token_type` | 7.40 | 7.40 |
| 1 | Composer | `memcpy` | 68.38 | 68.38 |
| 3 | Composer | `compose_scalar` | 39.28 | 131.83 |
| 4 | Composer | `resolve_props` | 33.99 | 37.82 |
| 6 | Composer | `Tag::test` | 27.07 | 35.40 |
| 11 | Composer | `_int_malloc` | 20.71 | 21.33 |
| 17 | Composer | `compose_node` | 15.55 | 301.37 |
| 19 | Composer | `resolve_block_map` | 13.61 | 300.38 |
| 23 | Composer | `resolve_flow_collection` | 10.45 | 120.07 |
| 25 | Composer | `resolve_flow_scalar` | 9.61 | 26.38 |
| 26 | Composer | `fold_lines` | 8.45 | 12.63 |
| 27 | Composer | `float_like` | 8.04 | 8.04 |
| 30 | Composer | `malloc` | 6.92 | 31.38 |
| 2 | AST conversion | `to_fixed_offset_length` | 41.35 | 41.35 |
| 5 | AST conversion | `Converter::convert_ast` | 30.71 | 97.20 |
| 10 | AST conversion | `_int_malloc` | 21.04 | 21.30 |
| 18 | AST conversion | `Index::node` | 15.26 | 30.15 |
| 9 | Drop returned file | `_int_free_merge_chunk` | 22.28 | 35.52 |
| 24 | Drop returned file | `free` | 10.05 | 50.59 |
| 29 | Drop returned file | `_int_free_maybe_trim` | 7.16 | 7.16 |

### Reproduce the phase attribution

Create `target/m5-parse` and save the following as `target/m5-parse/probe.rs`.

```rust
use std::{hint::black_box, time::Instant};

use oxyaml_syntax::{ParseOptions, ParsedFile, parse};

#[inline(never)]
fn build(text: &str) -> ParsedFile {
    black_box(parse(black_box(text), &ParseOptions::default()))
}

#[inline(never)]
fn teardown(file: ParsedFile) {
    drop(black_box(file));
}

#[inline(never)]
fn cst_build(text: &str) {
    let arena = bumpalo::Bump::new();
    drop(black_box(oxyaml_syntax::cst::parse(black_box(text), true, &arena)));
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let text = std::fs::read_to_string(&args[2]).unwrap();
    match args[1].as_str() {
        "parse" => teardown(build(&text)),
        "cst" => cst_build(&text),
        "time" => {
            let mut builds = Vec::new();
            let mut drops = Vec::new();
            for _ in 0..5 {
                let t = Instant::now();
                let file = build(&text);
                builds.push(t.elapsed());
                let t = Instant::now();
                teardown(file);
                drops.push(t.elapsed());
            }
            builds.sort_unstable();
            drops.sort_unstable();
            println!("parse return {:?}, ParsedFile drop {:?}", builds[2], drops[2]);
        }
        _ => panic!("expected parse, cst or time"),
    }
}
```

Use the PATH above, an unambiguous `profiling` build and Bash. The two
dependency globs below each resolved to one library in this worktree.

```bash
taskset -c 0-2,4-6 cargo build --profile profiling -p oxyaml_syntax --lib
bump_libs=(target/profiling/build/bumpalo/*/out/libbumpalo-*.rlib)
text_size_libs=(target/profiling/build/text-size/*/out/libtext_size-*.rlib)
taskset -c 0-2,4-6 rustc --edition=2024 -C opt-level=3 -C lto=thin -C debuginfo=2 \
  -L "dependency=$(dirname "${bump_libs[0]}")" \
  -L "dependency=$(dirname "${text_size_libs[0]}")" \
  --extern oxyaml_syntax=target/profiling/liboxyaml_syntax.rlib \
  --extern "bumpalo=${bump_libs[0]}" target/m5-parse/probe.rs -o target/m5-parse/probe
input=tools/bench/results/big.yaml
for run in 1 2 3; do
  taskset -c 0-2,4-6 target/m5-parse/probe time "$input"
done
for scope in build teardown cst_build; do
  mode=parse
  if [ "$scope" = cst_build ]; then mode=cst; fi
  taskset -c 0-2,4-6 valgrind --tool=callgrind --collect-atstart=no \
    --toggle-collect="probe::${scope}*" --callgrind-out-file="target/m5-parse/${scope}.cg" \
    target/m5-parse/probe "$mode" "$input"
done
for scope in build teardown; do
  taskset -c 0-2,4-6 valgrind --tool=callgrind --collect-atstart=no \
    --toggle-collect="probe::${scope}*" --separate-callers=48 --separate-recs=48 \
    --callgrind-out-file="target/m5-parse/${scope}-context.cg" \
    target/m5-parse/probe parse "$input"
done
callgrind_annotate --auto=no --inclusive=no --threshold=100 target/m5-parse/build.cg
callgrind_annotate --auto=no --inclusive=no --threshold=100 target/m5-parse/teardown.cg
```

In the two context dumps, resolve the compressed `fn` and file names and sum
self-cost rows, skipping the cost row associated with each `calls=` record.
Split each `fn` name at the apostrophes, dropping numeric recursion markers.
Every counted row had the collection wrapper in its context. Use the closest
phase frame to the leaf. `Lexer<…>` marks lexer work and `Parser` methods and
`cst::parser::parse` mark CST construction, including the callback and its
descendants. Lexer source lines inlined in the CST entry count as lexer work.
`compose::` and `doc::header_comments::` mark the composer, `ast::` marks AST
conversion, and `probe::teardown` marks returned-file drop. Charge the rest
to parse housekeeping. For each phase, add the row to self Ir for the leaf
and to inclusive Ir for the distinct symbols in its context. Rank the
`(phase, function)` rows by self Ir across phases, take 30, then group them
for display. Verify the sum of all self Ir against `summary:` in each dump.
The context-based sum avoids the inflated inclusive counts that
`callgrind_annotate --inclusive=yes` gives for recursive parser and composer cycles.
[Callgrind format](https://valgrind.org/docs/manual/cl-format.html).

## What the M1 WIP tried

`git diff main...origin/wip/m1-1.7-parse-perf` shows one commit, `f5ccaa6b`,
with 25 changed files (+419/−222). It streams top-level CST nodes to a
stateful composer and header collector, tracks maximum parser stack height
to select a large-stack worker or iterative drop, moves rarely present node
metadata behind a box, preallocates collections and AST index vectors,
switches alias/anchor maps to a fixed Fx hash, and adds a first-byte scalar
resolver filter and an ownership handoff for strings. The lexer and
`token_type` are unchanged. The commit records a build failure. This review
was static and there are no measured gains for that tip.
[WIP commit](https://github.com/marwanvx/oxyaml/commit/f5ccaa6b1f9ab80199511acb6704106d8782cc55).

- **Salvage individually.** Size output vectors from known emitted item
  counts, split rare metadata from common records, specialize scalar
  dispatch conservatively and move decoded strings where their source
  need not be retained. Preserve YAML 1.1 exponent-only scalars such as
  `e5`, tag test order, the formatter's retained source, custom tags and
  binary modes. WIP index capacity uses absolute root end offset divided
  by eight, which increasingly overallocates on this multi-document file.
  Bound any estimate by the individual document or use exact counts.
- **Leave the WIP streaming/drop patch behind.** Current CST storage is in
  a bump arena, released before AST conversion, and measured CST cleanup
  is tiny. The current arena-backed CST cannot be sent to the WIP's
  scoped worker. Tracking a depth bound at collection creation can still
  replace the depth walk if it is sound for malformed tokens and unwind.
  Fixed hashing has no benefit here (no anchors or aliases) and would
  change collision behavior for names from untrusted input.
- The shipped M1 arena change supplies historical evidence for reducing
  work after CST construction. On that revision, whole parse moved from
  178–181 to 144–150 ms and 795.5M to 653.4M Ir, with CST build and drop
  at 57–62 ms in both cases. [M1 measurements](https://github.com/marwanvx/oxyaml/blob/908a5c0d/STATUS.md).

## Ranked changes within the staged port

Ranges are engineering estimates in **M Ir saved per big parse to return**.
They are based on the observed phase budgets and savings from removing
part of each named hotspot. They exclude gains from freeing the output.

| Rank | Change | M Ir saved | Basis and parity check |
|---:|---|---:|---|
| 1 | Reduce composer node and pair copies. Set metadata out of line and construct compact records in the destination collection. Reserve from known item counts. | 32–56 | Composer `memcpy` costs 68.38M Ir, with 31.56M under `compose_node` and another 26.35M under block-map and flow resolution. Remove roughly half to three quarters of this work, plus some growth overhead. Preserve ranges, source tokens, comments, tags and anchor identity. |
| 2 | Dispatch common untagged scalars to fewer ordered tag tests. Decode simple single-line text once and move the result when safe. | 25–42 | `Tag::test` has 35.40M inclusive Ir. `malloc` below `Tag::resolve_scalar` alone has 17.73M inclusive Ir. These use separate work from the collection record copies above. Keep the existing paths for multiline, quoted escapes, UTF-16 edge cases, version changes and explicit/custom tags. |
| 3 | Pass typed spans from lexer to parser, fold common `next`/`step` states and reduce CST token-vector growth. | 22–40 | `next`, `step` and `token_type` have 52.88M combined self Ir. Token-vector reserve has 10.51M more. Remove repeated classification and some state/vector work while preserving markers, offsets and error recovery in CST replay. |
| 4 | Replace the two line-position searches per eligible AST range with one next-line-start query and an end-of-file check. | 18–30 | `to_fixed_offset_length` is 41.35M self Ir. For a normal range with line starts, shortening needs a line start in `(start, end]` and an end at or before the final recorded start. Retain the last-character logic and handle missing starts, EOF and degenerate ranges explicitly. Test AST ranges on CRLF, astral text and with and without a final newline. |
| 5 | Scan the current line and simple scalar runs by bytes with bounded slices. Cache and reuse line ends and avoid repeated UTF-8 boundary checks where delimiters prove the bounds. | 16–29 | `get_line` and `parse_plain_scalar` sum to 35.65M self Ir, plus inlined slices in the lexer dispatcher. The estimate uses only lexer work. Preserve flow/indent handling, sentinel tokens and UTF-16 lookahead semantics. |
| 6 | Resolve whitespace-only property spans directly. Keep generic comment, tag, newline and error handling for the other spans. | 10–18 | `resolve_props` has 33.99M self Ir. Estimate covers its own instructions only, to avoid counting its copies twice. |
| 7 | Cut AST indexing and allocation overhead. Use document-relative sizing or exact counts and avoid string clones where ownership can be shared. | 8–17 | `Index::node` has 30.15M inclusive Ir and `malloc` below AST conversion costs about 23.30M Ir outside indexing. Excludes range searches and composer allocation savings. Keep preorder `SourceId`, alias resolution and AST limits. |
| 8 | Carry a checked depth bound from CST construction and skip the separate walk on shallow files. | 3–6 | The walk costs 6.80M Ir. Keep the fallback and account for work added to the parser. |

The ranges total 134–238M Ir if the phase savings hold together. That leaves
428–532M Ir. Dividing by the measured 5.06M Ir/ms (666.07M over the probe's
131.56 ms middle median) yields roughly 85–105 ms. The midpoint is about
95 ms. Each row is a hypothesis, with possible interactions between compiler
inlining, allocation and data layout. No optimization was benchmarked.
Native wall time and simulated Ir also respond differently to memory locality
and CPU frequency. The fixture has no malformed input, alias expansion,
non-ASCII text or large single-document tree, so this estimate applies to
`big.yaml` on this machine.

## What 20 ms would require

The current parse needs about 6.6× fewer instructions at today's throughput.
Even eliminating the whole 220.8M-Ir CST stage would leave about 88 ms at
that rate. Conversely, cutting composer and AST costs to zero would still
leave about 44 ms of lexer and parser work. A faithful implementation of the
**observable** eemeli/yaml and yls behavior can still change its internals.
A literal translation with separate CST, composed tree and AST passes has
no credible 20 ms path in this profile.

The structural candidate is a byte-range lexer feeding compact typed tokens
or parser events into an indexed arena. Compose directly from the token
ranges or a compact lossless token tape, keep trivia by range, and expose
the yls AST and source views from shared records. Build only the payloads
that require decoding and share those between consumers. Keep error
recovery and directive state at document boundaries, and store line and
range information where the lexer or parser already knows it. This targets
per-token state overhead, large serial copies, repeated tree walks and
scalar allocations together. Incremental reparse can reduce edit latency
but cannot satisfy a full-file parse budget.

A first prototype would need to demonstrate a credible path to roughly
101M Ir on `big` and then prove 20 ms with native release timings. Report
return and teardown separately and track peak RSS. Before proposing the
rewrite for release, replay CST, composed document, AST and LSP parity
against the pinned oracle, including invalid input, comments and source
tokens, Unicode, multi-document streams, no trailing newline, custom tags,
aliases and nesting limits. The checkpoint leaves the 20 ms gate for the
owner to decide against these numbers.
