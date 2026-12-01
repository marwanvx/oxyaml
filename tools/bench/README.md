# Benchmarks

`drive.mjs` is a minimal LSP client. It starts a server, opens one file, waits for diagnostics,
makes 10 edits (alternating a valid value and a schema error on `replicas`), then times one
completion and one hover. It prints JSON: initMs, openToDiagMs, diagCount, sample messages,
badEdit (the schema error the server reported), editToDiagAvgMs, completionMs, hoverMs, peakRssMB.

```sh
node tools/bench/gen.mjs tools/bench/results        # then run the curl it prints
SCHEMA=file://$PWD/tools/bench/results/deployment.json
node tools/bench/drive.mjs "node tools/oracle/node_modules/yaml-language-server/bin/yaml-language-server --stdio" tools/bench/results/small.yaml $SCHEMA
node tools/bench/drive.mjs "target/release/oxyaml --stdio" tools/bench/results/small.yaml $SCHEMA
```

Baseline numbers and the machine they came from are in ../../STATUS.md. Every number there names
the command that produced it.
