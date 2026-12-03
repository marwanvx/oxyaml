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
its own errors and records panics separately. The raw comparison includes edits on Prettier-rejected
inputs. The oracle-guarded score suppresses those edits using `prettierError`. The two local scores
instead suppress edits based on `oxyamlSyntaxErrors`, first using all errors and then excluding
`DUPLICATE_KEY`. The syntax audit runs once per input outside the formatting timings.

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

## Round 2

The baseline is the probe at `e3a0ac2e`. Counts below are matches out of 793 for `all` and 3,953
for `full`. The percentage combines the two sets and uses the oracle guard.

| Variant | Raw all / full, before → after | Oracle-guarded all / full, before → after | Guarded after |
| --- | ---: | ---: | ---: |
| Default | 721 / 3,353 → 747 / 3,679 | 738 / 3,387 → 764 / 3,713 | 94.33% |
| `singleQuote: true` | 721 / 3,352 → 747 / 3,678 | 738 / 3,387 → 764 / 3,713 | 94.33% |
| `bracketSpacing: false` | 719 / 3,352 → 747 / 3,678 | 736 / 3,386 → 764 / 3,712 | 94.31% |
| `proseWrap: always` | 684 / 2,926 → 744 / 3,614 | 701 / 2,960 → 761 / 3,648 | 92.90% |
| `printWidth: 40` | 710 / 3,222 → 746 / 3,669 | 727 / 3,256 → 763 / 3,703 | 94.10% |
| `trailingComma: none` | 721 / 3,353 → 747 / 3,679 | 738 / 3,387 → 764 / 3,713 | 94.33% |
| Combined custom | 661 / 2,290 → 738 / 3,524 | 678 / 2,325 → 755 / 3,559 | 90.90% |

1. The adapter keeps indentation for block sequences in maps and one space after a dash at either
   tab width. Those defaults already matched Prettier. It now lets fitting flow collections flatten,
   preserves trailing scalar spaces, returns empty output for blank input, and rewrites escaped
   double quotes and block-scalar header order at CST token boundaries. The default oracle-guarded
   count rose from 4,125 to 4,201.
2. The adapter uses the source comment column and the formatted key column to indent standalone
   comments after empty mapping values, including `{}` and `[]`. It checks that comment tokens
   remain in the same order and leaves scalars and inline comments alone. The count rose to 4,369.
3. The probe vendors the MIT-licensed `pretty_yaml` 0.6.0 source at upstream commit
   `8692d450e21b6dd8a573e561776e102cb5fdb171`. The printer patch is 85 insertions and 16 deletions
   in `src/printer.rs`. It gives flow values a break after the mapping colon, packs prose across
   source lines in `always` mode, and collapses extra blank lines after `---`. The count rose to
   4,477. The probe's dependency graph is isolated from the server workspace.
   [Upstream source](https://github.com/g-plane/pretty_yaml/tree/8692d450e21b6dd8a573e561776e102cb5fdb171).

Default formatting took 5.25 s over both sets for the candidate and 42.56 s for Prettier. The
candidate took 2.55 s before tuning. The adapter reparses files to find token boundaries and
measure comment columns. The timing excludes the local parser audit.

### Remaining default differences

This is a first-difference tally of the 269 oracle-guarded misses. A file can contain additional
differences after the first. The same classification finds 79 block-scalar differences with
`proseWrap: always` and 114 in the combined custom variant.

| First difference | Files | Example and disposition |
| --- | ---: | --- |
| Comment attachment or spacing | 137 | An outer comment after `sources:\n  - item` inherits the sequence indent. An own printer needs comment ownership across collections and blank lines. |
| Scalar fit or wrapping | 43 | `local_action: wait_for host=…` moves after the colon even though Prettier keeps it inline. The printer needs Prettier's nested fit and continuation rules. |
| Flow collections | 27 | A long `args: [` moves to a separate line in one printer only. Matching requires the same fit rules for nested groups, comments and commas. |
| Block scalars | 25 | `foo: \|-\n  \tbar` loses its content tab. A printer needs to preserve literal content and implement folded prose wrapping and indicator-relative indentation. |
| Blank lines or document markers | 12 | A blank line after a block scalar disappears before the following mapping key. Print these from document and scalar context. |
| Terminal newlines | 10 | `- \|+\n\n\n` loses two newlines. Chomping needs scalar context before the printer decides whether to add a final newline. |
| Complex keys and other syntax or layout | 9 | `? a` stays explicit in test-suite `7W2P`. A printer can handle key syntax on the CST. The misplaced BOM is a separate adapter-sized fix. |
| Quotes | 5 | `'a''b'` keeps single quotes where Prettier emits `"a'b"`. A token-level adapter can handle this. |
| Candidate parser rejection | 1 | `data/ansible-examples/tomcat-memcached-failover/roles/tomcat/tasks/main.yml` is accepted by Prettier. Printing over oxyaml's CST avoids requiring the candidate parser to accept it too. |

The guarded default score missed 98%, and every other variant missed 97%. Prefer a printer over
oxyaml's CST. Comment ownership, flow fitting and block-scalar content need coordinated changes,
and the local rejection behavior still needs to match Prettier.

### Syntax rejection audit

The probe runs `oxyaml_syntax::parse_with` with default options and reports each composed document's
error codes. Use the same probe command above, followed by this query for the difference between
the two rejection sets.

```sh
jq -r '.[] | select((.prettierError != null) != (.oxyamlSyntaxErrors | length > 0))
  | [.path, .prettierError, (.oxyamlSyntaxErrors | join(",")), .status] | @tsv' \
  tools/parity/out/format-probe/sets/default/files.json
```

| Set | Both reject | Oxyaml only | Prettier only | Both accept |
| --- | ---: | ---: | ---: | ---: |
| all | 100 | 4 | 1 | 688 |
| full | 92 | 3 | 5 | 3,853 |

Using all oxyaml parse errors gives 761/793 and 3,709/3,953 default matches. Ignoring duplicate-key
errors gives 763/793 and 3,710/3,953. Prettier sets `uniqueKeys: false`. Four Prettier-only
rejections still receive an edit under either local guard at default settings. The probe observed
zero candidate panics and zero disagreements with the yls recordings.

All seven oxyaml-only rejections carry only `DUPLICATE_KEY`.

- `broken/07-duplicate-key.yaml`
- `broken/20-duplicate-key-in-flow-mapping.yaml`
- `data/helm-charts/stable/aws-cluster-autoscaler/Chart.yaml`
- `data/kubernetes/hack/testdata/invalid-deployment-unknown-and-duplicate-fields.yaml`
- `data/yaml-test-suite/2JQS/in.yaml`
- `yls-tests/schemaValidation-20.yaml`
- `yls-tests/schemaValidation-25.yaml`

Prettier alone rejects six files. Five hit strict checks that oxyaml's diagnostics bypass and one
hits stricter base64 decoding in Prettier's bundled parser.

- `data/yaml-test-suite/9JBA/in.yaml`, comment separation
- `data/yaml-test-suite/DK4H/in.yaml`, multiline implicit flow-sequence key
- `data/yaml-test-suite/SU5Z/in.yaml`, comment separation
- `data/yaml-test-suite/X4QW/in.yaml`, comment separation
- `data/yaml-test-suite/ZXT5/in.yaml`, multiline implicit flow-sequence key
- `yls-tests/hover-24.yaml`, invalid character in a `!!binary` payload
