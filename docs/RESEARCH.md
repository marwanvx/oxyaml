# Research and evidence

Collected 2026-12-01. Background only; requirements live in openspec/.

## Demand
- yaml-language-server: 6,115,785 npm downloads in the week of 2026-11-23..29; 1,547★, 196 open issues.
- Red Hat YAML extension for VS Code: 30,206,613 installs (Marketplace API).
- Zed, Neovim (nvim-lspconfig), Helix, Sublime LSP all launch yls and therefore require Node.js.

## Pain (public issues)
- "Performance issue in used yaml parser makes usage prohibitively slow" — redhat-developer/vscode-yaml#1063
- "Opening large yaml file locks vscode" — redhat-developer/vscode-yaml#930
- "Git conflict causes high cpu usage & crash (heap out of memory)" — redhat-developer/vscode-yaml#239
- "Autocomplete and hover very slow with ansible schemas" — redhat-developer/vscode-yaml#446
- Zed users asking for a native alternative — zed-industries/zed discussion #54790
- Kubernetes CRD workarounds people built: kubernetes.nvim, yaml-ls-k8s, nvim-kube-schemas.

## Competitors (2026-12-01)
| Project | Lang | ★ | Notes |
|---|---|---|---|
| chdalski/rlsp (rlsp-yaml) | Rust | 12 | fast; in our test missed `replicas: "bad"`, 180 false style warnings on a valid file; no outside contributions |
| home-operations/yayamlls | Go | 36 | schema diagnostics/completion/hover; Flux HelmRelease/Kustomization focus |
| sebastienrousseau/noyalib-lsp | Rust | 1 | early |
| Biome 2.6 | Rust | — | YAML parse + Prettier-compatible format + 1 lint rule; no schema validation or completion |

## Benchmark (see STATUS.md for the table and commands)
yls 2.0.0: 2.2 s per edit and 1.24 GB on 50k lines; 250 ms per edit and 122 MB on 500 lines.

## Size of the reference
yls src: 14.6 k lines TS (+27.8 k test lines). Biggest parts: yamlSchemaService.ts 2,159; yamlCompletion.ts
1,793; schema validators (base + draft04/07/2019/2020) 2,219; code actions 448; hover 416.
It depends on eemeli/yaml (parser), ajv (settings), prettier (formatting).

## Prior art used for the approach
- Spec workflow: OpenSpec chosen (living specs updated on archive; about half the tokens of Spec Kit in
  one author's runs; built for incremental change). Sources: getlockstep.dev "Spec Kit vs Kiro vs OpenSpec vs BMAD (2026)";
  stackness.dev "Spec-driven development tools for coding agents" (2026-10-12).
- Lessons: heavy pipelines get abandoned, keep lanes (donalocallaghan.com/work/spec-driven); unattended SDD
  rots without domain concepts and a refactor step (wouteronarchitecture.com, Arius 7); 500k-line spec coding
  lessons (github.com/jlevy/speculate).
- Port verification: oracle before port, differential fuzzing, every number with its command
  (arunjay.dev "Porting mosh to Rust, and how I know it matches").
- Server architecture: ruff_server CONTRIBUTING (lsp-server + lsp-types, local/background tasks, Arc snapshots,
  no async; tower-lsp scheduler had ordering races); ty server cancellation (astral-sh/ruff#18273).

## Crates checked (crates.io, 2026-12-01)
lsp-server 0.10.0 (19.5 M dl, rust-analyzer), lsp-types 0.97, jsonschema 0.64 (134 M dl, drafts 4–2020-12),
referencing 0.64, saphyr-parser 0.4.1, yaml_parser 0.3 + pretty_yaml 0.6 (rowan CST + formatter, used by dprint),
rlsp-yaml-parser 0.11.3, biome_yaml_parser 0.7.3 (published but 58 downloads), line-index 0.1.2, text-size 1.1.1,
rowan 0.17, globset 0.4.22, ureq 3.5, insta 1.49, cargo-dist 0.34.
