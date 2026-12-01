# Benchmarks

`drive.mjs` is a minimal LSP client. It starts a server, opens one file, waits for diagnostics,
makes 10 incremental edits (alternating a valid value and a schema error on `replicas`), waits for the diagnostics of each version, then times one
completion and one hover. It prints JSON: initMs, openToDiagMs, diagCount, sample messages,
badEdit (the schema error the server reported), editToDiagAvgMs, completionMs, hoverMs, peakRssMB (Linux only).

```sh
node tools/bench/gen.mjs                    # writes tools/bench/results/{small,big}.yaml + deployment.json
node tools/bench/drive.mjs tools/bench/results/small.yaml tools/bench/results/deployment.json -- node tools/oracle/node_modules/yaml-language-server/bin/yaml-language-server --stdio
node tools/bench/drive.mjs tools/bench/results/small.yaml tools/bench/results/deployment.json -- target/release/oxyaml --stdio
node tools/bench/drive.mjs --init-only tools/bench/results/big.yaml tools/bench/results/deployment.json -- target/release/oxyaml --stdio
```
`--init-only` stops after `initialize` and prints only initMs and peakRssMB (for a server that has no
diagnostics, completion or hover yet).

Baseline numbers and the machine they came from are in ../../STATUS.md. Every number there names
the command that produced it.
