# Plan audit, 2026-12-01: decisions

A fresh-context review of all planning files, and the decisions taken on it. Already applied.
The audit itself is the appendix below; ids C/D/R/G/N refer to it.

## Structure (already done in code; docs must match)
- Crates: oxyaml_settings (NEW, lowest: Settings struct mirroring yaml.*/http.*/editor settings + .oxyaml.toml parsing; used by resolver, ide, server, CLI), oxyaml_syntax (parser + LineIndex: line/col + UTF-16, used by server AND CLI), oxyaml_schema (validator; defines trait SchemaLoader; no I/O), oxyaml_resolver (RENAMED from oxyaml_store: association + loading, implements SchemaLoader; only crate with network/disk), oxyaml_ide, oxyaml_server, oxyaml (bin, also hosts the CLI `oxyaml check`), xtask (repo automation: `cargo xtask ci` now; later corpus, parity-baseline, catalog tasks). fuzz/ is outside the workspace (exclude), added in M1.
- Graph: settings ← resolver, ide, server; syntax ← schema ← resolver ← ide ← server ← oxyaml.
- Toolchain pinned to Rust 1.100.1 in rust-toolchain.toml; rust-version = 1.100 (binaries ship; one supported toolchain; Renovate/Dependabot bumps it). Remove every "≥1.88".
- Profiles: release = thin LTO + line tables (used for local numbers); dist = fat LTO, codegen-units 1 (cargo-dist); profiling = full debug. Panic = unwind: the server wraps every request/notification handler in catch_unwind and answers with an InternalError response; add this as an M0 task + server-lifecycle requirement.
- One CI command: `cargo xtask ci` (fmt --check, clippy -D warnings, test). AGENTS commands table and SKILL point to it; no RUSTFLAGS.
- OpenSpec is invoked as `npx @fission-ai/openspec@2.2.0` — define once in AGENTS.md Commands; elsewhere say `openspec` (meaning that command).

## Dependencies (record in ARCHITECTURE.md "Dependencies" table: crate, version, why, alternative; one home)
- LSP types: gen-lsp-types 0.11 (generated from the official LSP 3.18 metamodel, used by ruff) — NOT lsp-types 0.97 (no release since 2024-06). lsp-server 0.10, line-index 0.1.2, text-size 1.1.1, crossbeam-channel.
- Parser: decided by the M0 bake-off (candidates below). Formatter candidate pretty_yaml 0.6.
- Schema: own validator port; jsonschema 0.64 only as a test oracle; referencing 0.64 for $ref resolution if it fits.
- HTTP: ureq 3 with feature platform-verifier (OS trust store: works behind TLS-inspecting corporate proxies). Cache dir: etcetera 0.11 (as ruff). Globs: globset 0.4. Logging: tracing + tracing-subscriber, written to stderr and `window/logMessage`; level via env OXYAML_LOG.
- CLI: clap 4. SARIF: serde-sarif 0.8 (or hand-written; decide in M4). Tests: insta 1.49. Microbenchmarks: gungraun 0.20 (instruction counts, Linux CI; successor of iai-callgrind) in crates/oxyaml_benchmark added in M1. Fuzz: cargo-fuzz (nightly, scheduled CI job, Linux). Release: cargo-dist 0.34, maturin 1.16 for PyPI.

## Plan consistency
- PERFORMANCE: the single home of every budget is the table in docs/PLAN.md (state platform: Linux x86_64 GitHub runner or the owner's machine, `--release` build, measured with tools/bench/drive.mjs). README, specs and tasks link to it, never restate numbers. Drop the "≥20×/≥8×/5–100×" multipliers; say "see budgets". Add the 50k-line parse ≤ 20 ms row there. Budgets are GATES only at M5; M0–M4 record the numbers in STATUS.md per milestone and CI guards regressions with gungraun instruction counts (from M1). drive.mjs runs at milestone ends and release, not on every PR.
- yls BASELINE numbers live only in STATUS.md (with the command). PLAN/README/RESEARCH/AGENTS link to it.
- PARITY: specs say "equal to the oracle, except differences listed in docs/DIFFERENCES.md". The % gates in PLAN are the corpus measurement; every remaining non-matching class must be either fixed or listed in DIFFERENCES.md before a milestone closes. Completion parity compares label, kind, insertText, filterText, sortText (not labels only). Formatting gate stays in PLAN only.
- M0 specs/tasks: remove scenarios needing diagnostics (M1) or hover (M3). M0 sync is verified by an internal test of document text after full/incremental edits and by the parity harness recording initialize/shutdown. Lifecycle parity = initialize result equal to the oracle's except entries in DIFFERENCES.md (capabilities we don't have yet, serverInfo).
- `yaml.validate:false` behaviour lives only in M1 yaml-syntax-diagnostics spec (covers syntax and, from M2, schema diagnostics); remove the copies.
- Launch flags: `--stdio` (default when none). `--node-ipc`, `--socket=`, `--pipe=` exit with code 2 and a clear message; other unknown flags are ignored.
- Parser bake-off (M0 design): criterion 1 = agreement with the oracle's parser (eemeli/yaml) on errors + ranges over the broken-YAML corpus; 2 = yaml-test-suite; 3 = speed/memory; 4 = lossless tree for formatting. Add candidate "port of eemeli/yaml lexer+composer".
- Corpus: committed manifest with pinned commit SHAs + a small committed smoke set (tools/corpus/smoke); full data fetched by `cargo xtask corpus` (not fetch.sh); CI caches it by manifest hash. Parity harness stays in Node (it must run yls); replay mode uses recorded oracle output so it needs Node but not yls. Fix C10 wording.
- tools/oracle has a committed package-lock.json (done); install with `npm ci --prefix tools/oracle`.
- tools/parity/baseline.json is created by an M0 task (`cargo xtask parity-baseline` or the harness's --record).
- Bench schema pinned to yannh/kubernetes-json-schema commit e62c03bd5a52fd34ff6ac28d083e2a300e0ae7c1 (done in gen.mjs); drive.mjs now uses incremental edits, matches diagnostics by uri+version and answers workspace/configuration per section (done).
- yls custom protocol (R5): add requirements to M2 schema-association (and tasks + parity cases): requests yaml/get/all/jsonSchemas, yaml/get/jsonSchema, yaml/registerCustomSchemaRequest + custom/schema/request + custom/schema/content (server→client), notifications json/schemaAssociations, yaml/registerContentRequest, yaml/schema/store/initialized, yaml/supportSchemaSelection, yaml/resultLimitReached (server→client). Check exact semantics in yls 2.0.0 source (pinned via tools/oracle).
- M2 also adds: workspace folders/multi-root, workspace/didChangeWatchedFiles for local schema files, re-validate open documents when a fetched schema arrives — each a requirement + scenario + task.
- M2 schema loading: fuzz target for schema parsing (untrusted remote input).
- M5: release targets listed once in distribution spec (linux x86_64/aarch64 gnu+musl, macOS x86_64/aarch64, windows x86_64/aarch64); "signed checksums" → GitHub artifact attestations + sha256 checksums. Claude Code plugin and winget: add to distribution spec + tasks. Add task: refresh the bundled SchemaStore catalog snapshot (`cargo xtask catalog`) before each release. Add task (needs owner OK, public): reserve the name `oxyaml` on crates.io/npm/PyPI. crates.io publishing of the bin is decided in M5 (now publish=false everywhere).
- VS Code extension (M5): contributes yaml.* settings like vscode-yaml; on activation, if redhat.vscode-yaml is enabled it does not start a server and offers to disable Red Hat's extension for the workspace. Scenario + task.
- CLI "faster than oracle" scenario: comparator is the parity harness running yls over the same files (state it), not a yls CLI.
- M2–M5 changes: keep proposal + specs; mark design.md/tasks.md as "draft — re-plan at milestone start against the archived specs and M0 parser decision" (one line at top). Add that step to AGENTS work loop.
- Every task has a verification command (G5): refactor tasks → `cargo xtask ci` + named check; status tasks → "STATUS.md updated with numbers from <command>".
- DIFFERENCES.md: fill planned entries (UTF-8 position encoding when offered, pull diagnostics when client supports, serverInfo, capabilities missing until their milestone, launch flags) each with "test:" placeholder to the planned test.
- Domain concepts: single home docs/ARCHITECTURE.md (update: Settings → oxyaml_settings, LineIndex → oxyaml_syntax, Association → oxyaml_resolver, SchemaLoader trait). AGENTS.md keeps one line pointing there.
- Session reading order: single home AGENTS.md; SKILL points to it. No-attribution rule: AGENTS.md only (SKILL may say "follow AGENTS.md commit rules"). Git identity check: SKILL preflight runs `git config user.email` and expects the noreply address.
- Agent/cost workflow (Opus/Sonnet, token reporting, identity) is owner-private: keep in AGENTS.md "Agents and cost"; contributor-facing rules go to CONTRIBUTING.md (build/test commands via cargo xtask ci, lanes, oracle-decides, DIFFERENCES rule, commit style). 
- New files to write: CONTRIBUTING.md, SECURITY.md (private vulnerability reporting via GitHub Security Advisories), CODE_OF_CONDUCT.md (Contributor Covenant 2.1, adopt by reference with link + contact via GitHub), CHANGELOG.md (Keep a Changelog, Unreleased).

---

## Appendix: the audit

I read all of the planning files and the tooling and ran `openspec validate --all --strict`: all 6 changes pass, so the problems below are in what the docs say, not in their format. No files were edited. I found about 55 problems, ranked by severity within each section.

## 1. CONFLICTS

**High**
- **C1. Speed and memory goals don't match the budgets.** `docs/PLAN.md:5` promises "≥20× faster on edits, ≥8× less memory", `AGENTS.md:6` says "5–100× faster", and the budgets in `PLAN.md:43,45` miss PLAN's own goal. Big-file edit: 2,156 ms against a 150 ms budget is only 14×. Small-file memory: 122 MB against 20 MB is only 6×. Fix: keep one goal stated as the budget table, and drop the multipliers or make the budgets meet them.
- **C2. Budgets are absolute in M0 but deferred to M5.** `m0 specs/server-lifecycle/spec.md:11` requires an answer to `initialize` within 10 ms in M0. `m0 design.md:33-34` says absolute budgets wait until M5, and `m1 tasks.md:11` also checks absolute budgets in M1. The plan doesn't say when budgets start to bind.
- **C3. `Settings` lives too high in the crate graph.** `docs/ARCHITECTURE.md:49` puts `Settings` in `oxyaml_server`. But `oxyaml_ide`, `oxyaml_store` and `oxyaml_syntax` (customTags, yamlVersion, schemas, format.*) need it, and so does the M4 CLI (`m4 design.md:15`, where `.oxyaml.toml` uses the same keys). None of these may depend on the server. Fix: a settings type in a low crate, the way `ruff_workspace` does it.
- **C4. `LineIndex` is said to be needed only at the server edge, but it isn't.** `ARCHITECTURE.md:38` and `AGENTS.md:40-41` say so, yet the CLI prints `file:line:column` and SARIF needs line and column too (`m4 specs/cli-check/spec.md:11,22`).
- **C5. Remote `$ref` breaks the "no I/O" rule.** `ARCHITECTURE.md:15` says `oxyaml_schema` does no I/O. Yet `m2 design.md:16` resolves `$ref` in `oxyaml_schema`, and `specs/schema-loading/spec.md:13-15` needs remote `$ref` fetched. Fix: `oxyaml_schema` defines a loader trait and `oxyaml_store` implements it. Write that down now.
- **C6. M0 specs require things M0 can't produce.** Several scenarios in M0 can only be checked once later milestones exist:
  - `document-sync/spec.md:13-15,20-22,31-33` and `server-lifecycle/spec.md:37-39` need diagnostics, which arrive in M1.
  - `server-lifecycle/spec.md:55-57` cancels a hover, and hover arrives in M3.
  - `m0 tasks.md:23,25` verify these scenarios in M0.
- **C7. Lifecycle parity can't reach 100% in M0.** The M0 exit gate (`PLAN.md:27`) is "lifecycle + sync parity". But `server-lifecycle/spec.md:21-23` advertises fewer capabilities than yls on purpose, and `serverInfo` differs. Separately, the sync category has no observable request in M0 (`tasks.md:25`).
- **C8. Completion parity is measured on labels only.** `PLAN.md:30` gates completion on "label parity ≥ 97%". `specs/completion/spec.md:7` requires labels, kinds, insert text, filter text and sort order, and `m3 design.md:20` also compares sortText and filterText.
- **C9. Specs demand exact equality but the gates accept less.** Every spec says "equal to the oracle" or "byte-identical" (for example `formatting/spec.md:7`), but the gates accept 97–99%. `m4 design.md:12` adopts `pretty_yaml` at 95%, while `PLAN.md:31` gates formatting at 98%. The remaining 1–3% of differences are neither required nor listed in `DIFFERENCES.md`, which contradicts `AGENTS.md:36`.

**Medium**
- **C10. The parity harness needs Node anyway.** `m0 proposal.md:13` says CI does "not need Node for every run", but the harness itself is a Node script (`m0 design.md:23`, `tools/parity/run.mjs`), so replay mode still needs Node.
- **C11. Pull diagnostics are a planned difference that isn't listed.** `ARCHITECTURE.md:24-25` adds pull diagnostics "when the client supports it". yls only pushes, VS Code supports pull, so oxyaml would behave differently there, and the harness waits for `publishDiagnostics`. The same goes for UTF-8 position encoding (`document-sync/spec.md:24-26`). `docs/DIFFERENCES.md` is empty.
- **C12. Release targets differ.** `m5 proposal.md:9` lists "Linux (gnu, musl)" without architectures and leaves out Emacs. `specs/distribution/spec.md:7,18` lists arm64 musl and Emacs.
- **C13. "Signed checksums" vs no signing.** `distribution/spec.md:7` asks for signed checksums. `m5 design.md:8` rules out code signing and cargo-dist produces plain checksums. Fix: say GitHub artifact attestations.
- **C14. The Claude Code plugin appears only once.** `m5 design.md:16` mentions it; it is not in the proposal, specs or tasks. winget (`design.md:19`) is in the same state.
- **C15. Where the openspec skills live.** `~/.claude/skills/oxyaml/SKILL.md:19` says `.claude/skills/`. The real copies are in `.agents/skills/`, with `.claude/skills/*` as symlinks to them.
- **C16. The oracle install command fails today.** `m0 tasks.md:10` and `AGENTS.md` use `npm ci --prefix tools/oracle`, but there is no `package-lock.json` and no task creates one. `SKILL.md:20` knows this; the task doesn't.

**Low**
- **C17. OpenSpec is called two ways.** `AGENTS.md:19` uses `npx @fission-ai/openspec@latest` (unpinned); `AGENTS.md:26`, `m*/tasks.md` and `SKILL.md:42` use a bare `openspec`.
- **C18. Crate descriptions disagree on scope.** `oxyaml_ide/Cargo.toml:3` leaves out rename, on-type formatting and code lens, which `ARCHITECTURE.md:8` lists.

## 2. DUPLICATES (with the place that should own it)

- **D1 (high). Performance budgets are in 6 places:** `PLAN.md:38-45`, `README.md:12`, `m3 completion/spec.md:31-36`, `m5 performance/spec.md:9-22`, `m1 tasks.md:11`, `m2 tasks.md:25`. Home: a `performance` spec created in M0, with PLAN, README and tasks linking to it.
- **D2. yls benchmark numbers are in 5 places:** `STATUS.md:11-12`, `PLAN.md:10`, `RESEARCH.md:27`, `README.md:10-11`, `AGENTS.md:65`. Home: `STATUS.md`, the only one that has the command.
- **D3. Parse budget "50k lines ≤ 20 ms":** `ARCHITECTURE.md:26` and `m0 design.md:21`, and it is not in the PLAN table. Home: the budget table.
- **D4. Domain concepts:** `AGENTS.md:39-44` and `ARCHITECTURE.md:34-49`. Home: ARCHITECTURE; AGENTS should only point to it.
- **D5. `yaml.validate:false` clears diagnostics:** `server-lifecycle/spec.md:37-39` and `schema-validation/spec.md:31-36`. The latter also changes M1 syntax diagnostics without a MODIFIED delta. Home: the `yaml-syntax-diagnostics` spec in M1.
- **D6. Session reading order:** `AGENTS.md:8-9` and `SKILL.md:23-26`, which differ slightly. Home: AGENTS.md.
- **D7. Lint and test commands:** `AGENTS.md:14-15`, `SKILL.md:37`, `ci.yml:22-24`. Home: one `just`/`cargo xtask ci` alias, with the others calling it.
- **D8. No-AI-attribution rule:** `AGENTS.md:54` and `SKILL.md:38`. Home: AGENTS.
- **D9. MSRV:** `Cargo.toml:8` and `SKILL.md:15`. Home: Cargo.toml.
- **D10. Competitor facts:** `PLAN.md:11`, `RESEARCH.md:21-24`, `AGENTS.md:65`. Home: RESEARCH.
- **D11. Parity gates:** `PLAN.md:27-32` and each `m*/tasks.md`. Home: PLAN, with tasks pointing to it.
- **D12. Archive rule:** `openspec/config.yaml:30`, `AGENTS.md:26`, and each tasks.md footer.

## 3. WEAK OR RISKY DECISIONS

**High**
- **R1. `panic = "abort"` in the release profile (`Cargo.toml:33`).** Any bug in one handler kills the whole server and the editor loses YAML support until it restarts. ruff and rust-analyzer use `catch_unwind` per request and answer with an error. Fix: unwind in release, plus a `catch_unwind` wrapper in the scheduler (add it to M0 task 5.2).
- **R2. The parser bake-off ranks criteria in the wrong order (`m0 design.md:19-21`).** It puts "yaml-test-suite pass rate" first, but the oracle's parser is eemeli/yaml, with its own error kinds, ranges and quirks. A spec-faithful parser can lose 99% syntax-diagnostic parity because its error recovery differs. Fix: make criterion (a) "agreement with eemeli/yaml errors and ranges on the broken corpus", and add the option "port eemeli/yaml's lexer and composer".
- **R3. The CI bench guard will be flaky (`m0 design.md:33`).** It fails on a >25% relative change in wall-clock time on shared GitHub runners, and `drive.mjs:5` reads `/proc`, so it only works on Linux. Fix: instruction-count benchmarks (CodSpeed or `iai-callgrind`, as ruff, oxc and biome do) for parse and validate. Keep `drive.mjs` as a release-time check on one pinned runner.
- **R4. Parity CI needs a corpus that isn't committed.** The corpus is not committed (`m0 design.md:32`, `.gitignore:3`) but the replay job needs it. That means fetching 3,000+ files from about 7 repos on every run. Fix: cache by manifest hash, plus a small committed smoke subset for PRs.
- **R5. The yls custom protocol is missing from every spec.** Requests such as `yaml/get/all/jsonSchemas`, `yaml/get/jsonSchema`, `yaml/registerCustomSchemaRequest` and `yaml/schema/store/initialized` are used by vscode-yaml, coc-yaml and the status-bar schema picker. "Drop-in" breaks without them.

**Medium**
- **R6. Release profile settings.** `lto="fat"` with `codegen-units=1` (`Cargo.toml:30-31`) applies to every `cargo build --release` used for benchmarks, so local and CI release builds are slow. Fix: thin LTO in `release` and a separate `[profile.dist]` with fat LTO for cargo-dist, as uv does. `strip=true` also loses symbols for crash reports; prefer `split-debuginfo`.
- **R7. Toolchain isn't pinned and MSRV isn't tested.** `rust-toolchain.toml:2` is `stable`, CI uses `dtolnay@stable`, and `RUSTFLAGS=-D warnings` plus clippy pedantic means each new Rust release can turn CI red. `rust-version=1.88` is never tested. Fix: pin an exact version and add an MSRV job.
- **R8. `RUSTFLAGS` set globally in CI (`ci.yml:10`).** It changes the build fingerprint, so CI builds don't match local ones. Fix: `cargo clippy ... -- -D warnings`, or `CARGO_BUILD_RUSTFLAGS` only in the clippy step.
- **R9. TLS roots behind corporate proxies.** `ureq` with rustls (`m2 design.md:19`) uses webpki roots by default, which fails behind TLS-inspecting proxies, the exact users of `http.proxy`. Fix: `rustls-platform-verifier` (native roots).
- **R10. A dependency choice is left open.** `m2 design.md:20` says "`etcetera`/`dirs`", which breaks the rule in `openspec/config.yaml:18` (each dependency needs a version, maintenance signal and alternative).
- **R11. `drive.mjs` doesn't measure what the budgets claim.**
  - Each edit resends the full text (`drive.mjs:28`), so incremental sync is never measured.
  - It answers `workspace/configuration` with yaml-shaped settings for every requested section (`drive.mjs:11`), so `http`, `[yaml]` and `editor` get garbage once oxyaml pulls them.
  - It takes the next `publishDiagnostics` without checking URI or version (`drive.mjs:9`), so a stale publish produces false timings.
  - The schema is attached twice, by modeline (`gen.mjs:33`) and by settings (`drive.mjs:11,23`).
- **R12. The bench schema is unpinned.** `gen.mjs:37` downloads from `yannh/.../master`, so the baseline can drift. Fix: pin a commit SHA.
- **R13. Generated bench files can be committed by accident.** `gen.mjs:5` writes `small.yaml`, `big.yaml` and `deployment.json` into `tools/bench/results`, but `.gitignore:4` only ignores `*.tmp`.
- **R14. The VS Code extension will clash with Red Hat's.** It contributes the same `yaml.*` settings (`m5 design.md:13`), so with redhat.vscode-yaml also installed users get duplicate setting contributions and two servers on the same files (double diagnostics). A detect-and-warn or disable strategy is needed.
- **R15. Unknown launch flags are silently accepted.** "Ignore unknown flags, serve on stdio" (`server-lifecycle/spec.md:7,14-16`): a client launching with `--node-ipc` or `--socket` expects that transport and will hang. Fix: support it or exit with a clear error.
- **R16. The fuzz plan is underspecified.** cargo-fuzz needs nightly (the toolchain is pinned to stable) and doesn't run on Windows. No CI fuzz job exists, and the workspace needs `exclude=["fuzz"]`. No fuzz target is planned for schema parsing in M2, which takes untrusted remote input, despite `AGENTS.md:49`.
- **R17. `fetch.sh` is Bash only.** `m0 design.md:29` uses it, but Windows is a supported platform and runs CI. Fix: an `xtask` in Rust or a Node script.
- **R18. All six changes are open at once.** M2–M5 specs were written before the parser choice and will go stale. Fix: keep M2+ as proposals only, and write design and tasks just in time.

**Low**
- **R19. `lsp-types` is maintained slowly.** ruff moved to its own fork; record this risk in m0 Decision 1.
- **R20. A 10 ms startup budget, measured from process spawn, is unrealistic on Windows and macOS runners.** State the platform the budgets apply to.
- **R21. Actions are not pinned by SHA** (`ci.yml:18-21`), and there is no `permissions: contents: read`.

## 4. GAPS

**High**
- **G1. `.gitattributes` is missing.** Without it, Windows CI checks files out with CRLF, which breaks insta snapshots and the byte and UTF-16 position tests on the corpus. Use `* text=auto eol=lf` and mark the corpus as binary.
- **G2. `tools/parity/baseline.json` is never created.** It is referenced by `m0 tasks.md:18`; task 4.1 only creates `recorded/`.
- **G3. No task does the yls catalog snapshot refresh.** `m2 design.md:23` says "refreshed by a release task", and `m5 tasks.md` doesn't have one.
- **G4. The "50× faster than the oracle" check has no tool.** The CLI scenario (`cli-check/spec.md:28-29`) compares against "running the oracle once per file", but yls has no CLI and no tool to run it that way is planned.
- **G5. Unverifiable tasks.** These break the rule in `config.yaml:20` that each task states its verification command:
  - refactor checks: `m0 4.3`, `m1 1.4 / 3.5`, `m2 1.4 / 3.5`, `m3 1.5 / 3.3`, `m4 2.3`
  - status updates: `m2 5.2`, `m3 4.1`, `m4 4.1`

**Medium**
- **G6. Missing OSS repo files:** CONTRIBUTING.md, SECURITY.md, CODE_OF_CONDUCT.md, CHANGELOG.md, `.github/ISSUE_TEMPLATE`, PULL_REQUEST_TEMPLATE, dependabot or renovate config, CODEOWNERS, `.editorconfig`, `rustfmt.toml`, `clippy.toml`. `m0 1.2` adds cargo-deny and typos but no `deny.toml` or `_typos.toml`.
- **G7. Package names aren't reserved.** `oxyaml` is free today on npm, crates.io and PyPI (checked: npm 404, crates.io no match, PyPI 404). No task reserves the names before going public.
- **G8. The bin crate can't be published as is.** It has no `publish=false` but depends on `publish=false` crates (`crates/oxyaml/Cargo.toml`), so `cargo publish` and `cargo install oxyaml` can't work. Decide which one is intended.
- **G9. No logging or tracing decision.** Nothing covers `tracing`, a log-level setting, `window/logMessage` or a log file. ruff has `ruff.logLevel`.
- **G10. No requirements for these LSP events:** workspace folders and multi-root, `didChangeWatchedFiles` for edits to local schema files, and re-validating open files when a fetched schema arrives (`m2 design.md:19` mentions the last one but there is no scenario for it).
- **G11. `DIFFERENCES.md` is empty** although M0 already plans differences: UTF-8 encoding, pull diagnostics, `serverInfo`, and capabilities.
- **G12. No microbenchmark crate.** There is no `crates/oxyaml_benchmark` (criterion or divan) for parse and validate; ruff, oxc and biome all have one.
- **G13. Neither session start nor CI checks the git identity.** `AGENTS.md:55` sets one per repo, but `SKILL.md`'s preflight doesn't check it, and there is no CI check of commit authors.

**Low**
- **G14. No `dist` profile or release workflow placeholder,** and no `merge_group` trigger in CI.
- **G15. `drive.mjs` splits its command on spaces** (`drive.mjs:3`), so paths containing spaces break.

## 5. NAMING AND STRUCTURE (compared with ruff, oxc and biome)

- **N1 (medium). A Settings or config crate is missing.** Add `oxyaml_settings` (or `oxyaml_workspace`, as ruff does) under `oxyaml_ide` and `oxyaml_store`; this resolves C3.
- **N2 (medium). Dev tooling in `tools/` mixes Node and Bash.** oxc puts Rust tooling in `tasks/` (its coverage and conformance runners), ruff uses `crates/ruff_dev` and `scripts/`, and biome uses `xtask/`. Use an `xtask/` for corpus fetch, the CI alias and baseline updates. Keep the oracle and LSP drivers in Node since yls needs Node anyway.
- **N3 (low). The name `oxyaml_store` is misleading.** It does association and loading, and could be read as storage. Suggest `oxyaml_schema_store` or `oxyaml_resolver`.
- **N4 (low). `editors/` arrives in M5.** oxc keeps `editors/vscode` in its repo; biome and ruff use separate repos. In-repo is fine, but note that it brings Node and a `package.json` into the main repo's CI.
- **N5 (low). Spikes need a home and an ignore rule.** `spikes/` (`m0 tasks.md:13`) is outside the workspace and not in `.gitignore`. Put them in `.gitignore` or a throwaway branch.
- **N6 (low). The repo mixes owner-private workflow with contributor rules.** Opus/Sonnet cost reporting and the `marwanvx` identity sit in `AGENTS.md`. Before going public, move the public part to CONTRIBUTING.md and keep the agent-specific part in AGENTS.md or CLAUDE.md.
- **N7 (low). `.claude/skills/*` are committed as symlinks,** which become plain text files on Windows checkouts.

## The 5 most important fixes
1. **Fix the parser bake-off criteria (R2).** Rank by agreement with eemeli/yaml errors and ranges first, and add "port eemeli/yaml" as a candidate. Otherwise the 99% syntax-parity gate in M1 may be unreachable.
2. **Fix the crate boundaries now (C3, C4, C5, N1).** Move `Settings` into a low crate, make `LineIndex` usable by the CLI, and have `oxyaml_schema` define a loader trait that `oxyaml_store` implements.
3. **Drop `panic = "abort"` and add per-request `catch_unwind` (R1).** Add a `[profile.dist]` for fat LTO and use thin LTO in `release` (R6).
4. **Give budgets and parity targets one home and make them consistent (C1, C2, C8, C9, D1).** Create the `performance` spec in M0, align the speed and memory multipliers with the budgets, measure completion parity on the fields the spec names, and list every accepted divergence in `DIFFERENCES.md` (G11).
5. **Make M0 and CI actually runnable:**
   - move the diagnostics, hover and validate scenarios out of the M0 specs (C6, C7)
   - add `.gitattributes` (G1)
   - create a lockfile for `tools/oracle` (C16) and `tools/parity/baseline.json` (G2)
   - cache the corpus by manifest hash (R4)
   - replace the wall-clock CI bench guard with instruction-count benchmarks (R3)
   - pin the toolchain and add an MSRV job (R7)
