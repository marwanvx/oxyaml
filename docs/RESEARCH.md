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

## Benchmark
Measured numbers for yls and rlsp-yaml, with commands: [STATUS.md](../STATUS.md#measured-numbers).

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
Maintenance signals behind the choices in [ARCHITECTURE.md](ARCHITECTURE.md#dependencies) (versions live there):
lsp-server 19.5 M downloads (rust-analyzer); `lsp-types` has had no release since 2024-06, while
gen-lsp-types is generated from the LSP 3.18 metamodel and used by ruff; jsonschema 134 M downloads
(drafts 4–2020-12); saphyr-parser 14.6 M downloads; yaml_parser + pretty_yaml (rowan CST + formatter,
used by dprint); rlsp-yaml-parser; biome_yaml_parser published but 58 downloads; ureq with
`platform-verifier` uses the OS trust store (corporate TLS-inspecting proxies); gungraun is the
maintained successor of iai-callgrind.
