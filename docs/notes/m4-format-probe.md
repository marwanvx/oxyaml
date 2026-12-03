# M4 formatter probe

From the worktree root, with the pinned oracle and corpus already available:

```sh
export PATH=/home/marwan/.rustup/toolchains/1.100.1-x86_64-unknown-linux-gnu/bin:$PATH
cargo build --release --locked --manifest-path tools/format-probe/Cargo.toml --target-dir target/format-probe
node tools/parity/format-probe.mjs target/format-probe/release/oxyaml-format-probe
```

Pass `--expected-only` in place of the binary path to run just Prettier. An optional set and then
variant narrow the run, for example `--expected-only broken default`. The summary, per-file results,
and byte-level outputs are written to `tools/parity/out/format-probe/`. Use `jq` on `summary.json` for
counts and timings, and `diff -u` on a corresponding pair under `expected/` and `actual/` to inspect
an individual mismatch.

The probe uses the parity harness's file selection, including its exclusion of test-suite `out.yaml`
files. `all` is the union of smoke, broken, Unicode, and yls fixtures. Prettier runs directly with the
oracle's bundled plugins. Both formatters run serially and their timings sum formatting calls only,
excluding process startup, file I/O, and comparisons. `default` and `custom` are also checked against
the yls recordings. The combined custom run includes four-space indentation. Each individual option
changes one default at a time.

Prettier errors produce the original bytes, as in yls. The Rust probe also preserves the source on
its own errors and records panics separately. The raw comparison exposes cases where the candidate
would edit a file rejected by Prettier. The guarded score models suppressing those edits with oracle
knowledge and provides an upper bound for a future local rejection guard. Neither runner writes to
the corpus.

`pretty_yaml` is MIT and oxyaml is `MIT OR Apache-2.0`. The latest non-yanked release in the
[crates.io index](https://index.crates.io/pr/et/pretty_yaml) was 0.6.0 on 2026-01-09. The
[crates.io metadata](https://crates.io/api/v1/crates/pretty_yaml?include=downloads) returned
1,059,999 total downloads and 272,233 recent downloads on 2026-12-03. The last release was about
11 months old on the measurement date.

```sh
curl -fsSL https://index.crates.io/pr/et/pretty_yaml | jq -s 'map(select(.yanked | not)) | last | {vers, pubtime}'
curl -fsSL -A 'oxyaml formatting evaluation (https://github.com/marwanvx/oxyaml)' \
  'https://crates.io/api/v1/crates/pretty_yaml?include=downloads' | jq '.crate | {downloads, recent_downloads}'
```

## Prettier baseline

Run `node tools/parity/format-probe.mjs --expected-only`. On Linux x86-64 with Node 24.21.0
and an Intel Core i7-2600, Prettier 3.10.1 rejected the same 198 of 4,746 inputs under every
variant. Both recorded configurations agreed with all 4,746 yls results (readable text in `all`
and SHA-256 digests in `full`).

| Set | Files | Prettier rejected |
| --- | ---: | ---: |
| full | 3,953 | 97 |
| smoke | 100 | 4 |
| broken | 30 | 27 |
| unicode | 10 | 0 |
| yls | 653 | 70 |
| all | 793 | 101 |

| Variant | Prettier, full + all (s) |
| --- | ---: |
| Default | 42.99 |
| `singleQuote: true` | 40.67 |
| `bracketSpacing: false` | 39.95 |
| `proseWrap: always` | 41.91 |
| `printWidth: 40` | 40.20 |
| `trailingComma: none` | 39.45 |
| Combined custom | 43.25 |

Sum `sets.full.prettierMs` and `sets.all.prettierMs` in each `summary.json` for the total.

The probe build is pending availability of `tiny_pretty` 0.2.1, the only missing transitive crate.
Consequently, Rust match counts, timings, mismatch classes, and a formatter choice remain open.
