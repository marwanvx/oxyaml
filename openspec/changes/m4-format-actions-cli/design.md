# Design

## Context
See proposal.md. yls 2.0.0 (oracle, source in `tools/oracle/node_modules/yaml-language-server/out/src/languageservice/services/`):
- `yamlFormatter.js`: Prettier 3.10.1 (`parser: yaml`) over the whole text; options `tabWidth` (`tabWidth || tabSize`), `singleQuote`,
  `bracketSpacing`, `proseWrap` (always/never, else preserve), `printWidth`, `trailingComma` (false → none, else all). One edit replacing
  the whole document, none when output equals input, none when `yaml.format.enable` is false, none on any Prettier error.
- `yamlOnTypeFormatting.js`: 40 lines, only `ch === "\n"`; four text rules (indent after `:`, `|` indent, `- ` continuation).
- `yamlCodeActions.js`: 8 sources, driven by the request's diagnostics (and range for string→block): jump to schema (only if client
  supports `showDocument`), tab→space (one line, all lines), delete unused anchor, convert to boolean, flow→block (`FlowStyleRewriter`),
  string→folded/literal block (`BlockStringRewriter`), fix map key order (CST sort), enum/property quick fixes.
- `yamlCodeLens.js`: one lens per schema URL per document, command `JumpToSchema`; `resolveCodeLens` is identity.

## Goals / Non-Goals
**Goals:** results equal to the oracle's on the corpus (gates: docs/PLAN.md); a CLI sharing the engine. **Non-Goals:** our own style choices.

## Decisions
1. **Formatter:** the oracle is Prettier's YAML printer, so the gate is byte equality with it. Task 1.1 measures `pretty_yaml` (0.6) against
   `prettier.format` on the corpus (script in `tools/parity`, oracle's Prettier from `tools/oracle/node_modules`); adopt it if its
   mismatch classes are patchable up to the gate, otherwise write a printer over our CST. Decide from the measured classes, not by guess.
   Alternative: Biome's YAML formatter (unstable crates).

   **Measured.** Build with `cargo build --release --locked --manifest-path tools/format-probe/Cargo.toml --target-dir target/format-probe`
   and run `node tools/parity/format-probe.mjs target/format-probe/release/oxyaml-format-probe`. Three tuning passes took
   default oracle-guarded byte matches from 4,125/4,746 to 4,477/4,746 (94.33%). The other six variants reached
   90.90–94.33%, below the 97% probe target. The actual oxyaml parse-error guard reached 4,470/4,746 for default.
   The remaining comment attachment, value fitting and block-scalar differences favor a printer over oxyaml's CST.
   The [probe notes](../../../docs/notes/m4-format-probe.md) have the per-variant counts and the 13 rejection disagreements.
2. **On-type, code actions, lens:** direct ports of the four files above; code actions take the diagnostics the client sends (as yls),
   edits built by one shared helper (`createWorkspaceEdit` equivalent). Rewriters (`flow-style-rewriter`, `block-string-rewriter`) are
   ported with their tests. Commands (`JumpToSchema` etc.) go through `workspace/executeCommand`: check capabilities in `yamlServerInit.js`.
3. **CLI:** `clap`, `ignore` (gitignore-aware walking), `rayon` for parallel checks; SARIF 2.1.0 hand-written types if `serde-sarif`
   is not maintained (decide in 3.2). Positions via `LineIndex`. Versions: docs/ARCHITECTURE.md.
4. **CLI config:** `.oxyaml.toml` with the same keys as `yaml.*`, parsed by oxyaml_settings into the server's `Settings`.
5. **Parity categories:** add `formatting` (several option sets per file), `on-type`, `code-actions` (request with the oracle's own
   diagnostics for the file, plus whole-file range), `code-lens` to `tools/parity/categories/`; record the oracle first.

## Risks / Trade-offs
- Prettier YAML quirks (comments, long flow collections, prose wrap) → one fixture per quirk; deliberate deviations in docs/DIFFERENCES.md.
- Formatting is the largest unknown: 1.1 is a measurement gate; if the gate is out of reach with `pretty_yaml`, split the printer work into its own task group.
