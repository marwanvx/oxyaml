# Parser bake-off (task 3.1)

Inputs: 30 broken files, 402 yaml-test-suite in.yaml (94 marked `error`), 3551 corpus files (6 of which eemeli reports errors for). Oracle = eemeli/yaml 2.8.3 `parseAllDocuments`, errors only (not warnings), line = 1-based line of `err.pos[0]`. Candidates report only their first error.

| Parser | Broken: first-line / verdict | Test-suite verdict | Corpus verdict | Corpus first-line | False errors | Missed errors | big ms | small ms | big RSS MB | Lossless / ranges |
|---|---|---|---|---|---|---|---|---|---|---|
| eemeli/yaml 2.8.3 | 30/30 / 30/30 | 99.3% (399/402) | 100% | 100% | 0 | 0 | 1712.3 | 25.40 | 211.4 | AST+CST tokens, ranges |
| yaml_parser | 15/30 / 25/30 | 88.6% (356/402) | 99.9% | 99.9% | 1 | 3 | 194.7 | 2.15 | 45.4 | yes / yes |
| saphyr-parser | 21/30 / 28/30 | 100% (402/402) | 99.9% | 99.9% | 0 | 2 | 65.4 | 0.69 | 4.5 | no / spans on events only; anchor is a numeric id, tag has no range |
| rlsp-yaml-parser | 19/30 / 25/30 | 100% (402/402) | 99.8% | 99.8% | 2 | 4 | 32.8 | 0.37 | 4.4 | no CST, but comments are Comment events and every event has a byte Span, anchor_loc/tag_loc present / yes |
| biome_yaml_parser | 21/30 / 28/30 | 100% (402/402) | 99.9% | 99.9% | 1 | 2 | 112.1 | 1.15 | 28.6 | yes / yes |

Speed: median of 10 parses, release build, parse-only (event stream consumed for saphyr/rlsp; CST built for yaml_parser/biome; Document built for eemeli; Node JIT warm-up included in the 10). big.yaml = 49,999 lines / 1.1 MB, small.yaml = 499 lines. RSS = one parse of big.yaml in a fresh process (includes the 1.1 MB input; for the event parsers no tree is built, so their RSS is a floor, not the cost of an AST).
Eemeli's own test-suite misses: 2JQS/in.yaml, 9MMA/in.yaml, SF5V/in.yaml (accepts invalid input or rejects valid).

## Health (crates.io API, 2026-12-01)
| Crate | Latest | Released | Downloads total / recent (90d) |
|---|---|---|---|
| yaml_parser | 0.3.0 | 2026-01-09 | 1.49M / 360k |
| saphyr-parser | 0.4.1 | 2026-11-25 | 14.6M / 10.6M |
| rlsp-yaml-parser | 0.11.3 | 2026-10-29 | 50k / 9.8k |
| biome_yaml_parser | 0.7.3 | 2026-11-18 | 58 / 58 |

## Tree (e)
- yaml_parser: lossless rowan CST (`tree.text() == input` for 399/400 sampled valid corpus files; one file did not round-trip; not investigated). Every node/token has `text_range()`; comments and whitespace are tokens. Typed `ast` module on top.
- saphyr-parser: not lossless. `Event::Scalar(value, style, anchor_id, tag)` carries only an anchor id (not name, no range) and a tag without range; comments are not emitted (no Comment event in the crate); events do carry a `Span` (start/end Marker).
- rlsp-yaml-parser: event stream is not a CST, but `Event::Comment` plus a `Span` on every event, `EventMeta{anchor, anchor_loc, tag, tag_loc}`; the optional loader attaches comments to AST nodes. Whitespace is not represented (derivable from spans).
- biome_yaml_parser: lossless rowan CST (`syntax().text_with_trivia() == input` for 400/400 sampled files), trivia (comments, whitespace) attached to tokens, all ranges via `TextRange`. API is Biome-internal and unstable (0.x, 58 downloads), needs biome_rowan/biome_yaml_syntax/biome_parser; it did build and was usable.

## Observations
- Nobody reports duplicate keys (07, 20): that is eemeli's composer-level check, not a parser error; whichever parser wins, duplicate-key detection is ours to write. Same for broken/08 (bad double-quote escape) in yaml_parser, which accepts it.
- Verdict agreement on the broken set: saphyr and biome 28/30, yaml_parser and rlsp 25/30. Dropping the 2 duplicate-key files and 15 (eemeli itself only warns on the unknown directive; every parser agrees) leaves saphyr/biome missing nothing else.
- First-line agreement is much lower (15-21/30) than verdict. Unclosed quotes (05, 06): eemeli reports the end of file/quote line, saphyr/rlsp/biome report where the quote opens (line 4-6 vs 7-8); yaml_parser matches. Unclosed flow collections (03, 04, 26, 27): eemeli, saphyr, rlsp and biome all point at the BAD_INDENT line, yaml_parser points one line early.
- eemeli's MULTILINE_IMPLICIT_KEY (11, 12, 17, 29, 30) is reported at the key line; saphyr and rlsp usually report the next line (the offending `:`/continuation), biome matches on 11, 12, 30. Fixing line parity with any candidate means mapping error codes in oxyaml, not trusting parser positions.
- rlsp-yaml-parser is the fastest (33 ms big, ~52x eemeli) but misses 18 (content after `---`), 23 (reserved plain scalar start `@`) and 24 (misaligned mapping in sequence), and invents 2 corpus errors: helm-charts/stable/mattermost-team-edition/values.yaml:383 (flow continuation indentation) and schemastore/src/test/vtcfg-v19.0.0/full_config.yaml:8 ("escape produces non-printable character U+0000", a valid \\0 escape).
- yaml_parser is the weakest on correctness: 356/402 on the test suite (it is "semi-tolerant"; e.g. 2G84/00, 3HFZ, 4EJS, 55WF), 1 false error on a valid Ansible file (ansible-examples/tomcat-memcached-failover/roles/tomcat/tasks/main.yml:23 "invalid indentation") and accepts bad escapes (08), nested mapping values (10) and multi-line implicit keys (11).
- saphyr-parser and biome_yaml_parser both pass 402/402 of the test suite and 99.9% of the corpus. saphyr has 0 false errors but 2 missed errors; biome has 1 false error (mattermost values.yaml:383, same file as rlsp) and 2 missed errors (the same two as saphyr).
- Missed by all four candidates (eemeli errors, parsers accept): helm-charts/stable/aws-cluster-autoscaler/Chart.yaml and kubernetes/hack/testdata/invalid-deployment-unknown-and-duplicate-fields.yaml. Both are DUPLICATE_KEY, which is a composer rule, not a YAML grammar error. The other misses: yaml_parser and rlsp accept the bad double-quote escapes in k8s-website/content/en/examples/pods/inject/envars-file-container.yaml (saphyr and biome catch it); rlsp also accepts kubernetes/cluster/addons/fluentd-gcp/fluentd-gcp-ds.yaml:117 and argo-cd/test/e2e/testdata/helm-crd/templates/instance.yaml:4 (UNEXPECTED_TOKEN in eemeli).
- Only saphyr (4.5 MB) and rlsp (4.4 MB) stay near-flat in memory; biome 28.6 MB and yaml_parser 45.4 MB are CST costs, eemeli 211 MB. Speed order on big.yaml: rlsp 33 ms < saphyr 65 < biome 112 < yaml_parser 195 << eemeli 1712.
- Crashes/panics across 3983 inputs: yaml_parser 0, saphyr 0, rlsp 0, biome 0.

## Reproduce
```
cd spikes/bakeoff
ls ../../tools/corpus/broken/*.yaml > lists/broken.txt   # lists/{suite,corpus}.txt: see run in notes below
find ../../tools/corpus/data/yaml-test-suite -name in.yaml | sort > lists/suite.txt
find ../../tools/corpus/data \( -name '*.yaml' -o -name '*.yml' \) -not -path '*/yaml-test-suite/*' | sort > lists/corpus.txt
cat lists/broken.txt lists/suite.txt lists/corpus.txt > lists/all.txt   # (absolute paths in the real lists)
node ref.mjs lists/all.txt > ref.jsonl                                # oracle errors
for p in yaml_parser:yp saphyr:sa rlsp:rl biome:bi; do cargo build --release --features ${p%%:*} --target-dir target/${p##*:}; done
node run.mjs          # candidates over all inputs -> cand/*.jsonl, metrics.json (all table columns)
# single numbers:
target/rl/release/bakeoff --bench ../../tools/bench/results/big.yaml 10        # median ms
/usr/bin/time -v target/rl/release/bakeoff --bench ../../tools/bench/results/big.yaml 1 2>&1 | grep Maximum
node ref.mjs --bench ../../tools/bench/results/big.yaml 10                     # eemeli
target/bi/release/bakeoff --lossless <files>                                   # round-trip check (yaml_parser, biome)
```
Per-file candidate output: `cand/<crate>.jsonl`; raw metrics incl. failing test-suite IDs and example files: `metrics.json`.
