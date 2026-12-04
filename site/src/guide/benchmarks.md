# Benchmarks

## Methodology

We measured how long an editor waits for diagnostics after an edit or after opening a file with the schema already loaded. We also recorded peak memory use. Both servers checked the same 500-line and 50,000-line YAML files against the same Kubernetes Deployment schema.

The results are medians from five sessions on an x64 Linux GitHub Actions runner with four AMD EPYC 9V74 CPU threads. The timings include yaml-language-server 2.0.0’s 200 ms validation delay because editors wait for it too.

[Reproduce the benchmarks on GitHub](https://github.com/marwanvx/oxyaml/blob/main/docs/benchmarks.md)
