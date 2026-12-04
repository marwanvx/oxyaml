# Release process

Releases are built with `cargo-dist` (`dist-workspace.toml`) and `maturin` (`pyproject.toml`).

## Cutting a release

1. Update `workspace.package.version` in `Cargo.toml` and add the release notes to `CHANGELOG.md`.
   For a stable release, set `version` in [the Claude Code plugin manifest](../editors/claude-code/.claude-plugin/plugin.json)
   to the same value. Both launchers read that field and download the archive and checksum from
   `v<version>`. The plugin manifest owns the version pin.
2. Merge to `main` and confirm [`.github/workflows/ci.yml`](../.github/workflows/ci.yml) is green.
3. Push a version tag matching `Cargo.toml` (for example `v1.0.0-rc.1` for a prerelease or `v1.0.0` for a stable release):
   ```sh
   git tag v1.0.0-rc.1
   git push origin v1.0.0-rc.1
   ```
   Prerelease tags mark the GitHub Release as a prerelease and skip publishing to PyPI.

## Workflows and jobs

### [`.github/workflows/release.yml`](../.github/workflows/release.yml)

- `plan`: runs `dist host --steps=create --tag=<tag>` on tag pushes (or `dist plan` on pull requests and `workflow_dispatch`), outputting the build matrix and `announcement_is_prerelease`.
- `build-local-artifacts`: compiles the eight release targets in `dist-workspace.toml`, packages archives and `.sha256` checksums, and creates GitHub artifact attestations.
- `build-global-artifacts`: generates `oxyaml-installer.sh`, `oxyaml-installer.ps1`, `oxyaml.rb`, `oxyaml-npm-package.tar.gz`, `source.tar.gz`, and `sha256.sum`.
- `build-wheels` ([`build-wheels.yml`](../.github/workflows/build-wheels.yml)): builds PyPI wheels for all eight targets using `PyO3/maturin-action` (`bindings = "bin"`).
- `host`: uploads the `cargo-dist` artifacts and creates the GitHub Release with `gh release create`.
- `publish-pypi`: uploads the built wheels to PyPI via Trusted Publishing (`pypa/gh-action-pypi-publish`). Skipped when `announcement_is_prerelease` is true.
- `announce`: post-release job that runs once `host` finishes.
- On tag pushes, `dispatch-follow-ups` waits for `announce`, moves the major action tag (such as `v1`) to the stable release commit, then starts install smoke tests for every release and registry publishing for stable releases.

### [`.github/workflows/install-smoke.yml`](../.github/workflows/install-smoke.yml)

Starts on dispatch from `release.yml`, on `release: [published]`, or on manual dispatch with a `tag` input.
It tests installs across `ubuntu-latest`, `ubuntu-24.04-arm`, `macos-latest`, and `windows-latest`.

- `unix`: tests `oxyaml-installer.sh`, `@marwanvx/oxyaml` packed from the release asset, `oxyaml.rb` from a local tap on macOS, and attached `.whl` files via `pip install --no-index` (skips with a notice if no wheels are attached to the GitHub Release; never falls back to PyPI).
- `windows`: tests `oxyaml-installer.ps1`, the same scoped npm package, attached `.whl` files (same `--no-index` rule), and a generated `winget` manifest set.
- The `action (v1)` job runs the local action with `version: v1` and checks that it installs the release binary with the cache disabled.
- Each installer must pass `oxyaml --version` (matching the tag version) and `oxyaml check` on a YAML file with a syntax error (non-zero exit naming the error).

### [`.github/workflows/bench-gate.yml`](../.github/workflows/bench-gate.yml)

Runs on `v*` tags (and `workflow_dispatch`) to check five-run medians against the budgets in [docs/benchmarks.md](benchmarks.md#performance-budgets).

### [`.github/workflows/publish.yml`](../.github/workflows/publish.yml)

Starts on dispatch from `release.yml` for a stable release, on a non-prerelease `release: [published]` event, or on manual dispatch with a `tag`.
It publishes to the VS Code Marketplace and Open VSX (one VSIX per platform, built from the release binaries), npm
(`@marwanvx/oxyaml` from `oxyaml-npm-package.tar.gz`) and the Homebrew tap (`oxyaml.rb` pushed to `<owner>/homebrew-tap`).
The npm job applies the scope to legacy release assets, fixes Windows extraction in the generated installer, and publishes the package publicly.
Install with `npm install -g @marwanvx/oxyaml` and run `oxyaml`.
The VSIX files are also attached to the release. The VS Code Marketplace uses
[GitHub Actions Trusted Publishing](https://code.visualstudio.com/api/working-with-extensions/publishing-extension#publish-with-github-actions-and-trusted-publishing)
with a policy for `marwanvx/oxyaml` and `publish.yml`. Repository secrets are `OVSX_PAT`, `NPM_TOKEN` and
`HOMEBREW_TAP_TOKEN` (fine-grained token with Contents read/write on the tap repository).
PyPI uses Trusted Publishing from `release.yml`.

## Zed registry submission

After the first stable GitHub Release, smoke test an `editors/zed` dev install with the managed
binary. Open a plain YAML file, a GitHub Actions workflow, a Compose file, and a Kubernetes
manifest. Check the YAML server selection, schema diagnostics, and cache reuse after restarting Zed.

Prepare these three changes in a checkout of [`zed-industries/extensions`](https://github.com/zed-industries/extensions).

1. Add `extensions/oxyaml` as a Git submodule using
   `git submodule add https://github.com/marwanvx/oxyaml.git extensions/oxyaml`.
   Pin the `extensions/oxyaml` gitlink to the verified commit reachable from oxyaml's `main`.
2. Include the generated `.gitmodules` entry for `extensions/oxyaml` with the HTTPS URL.
3. Add this entry to `extensions.toml`, using the version from
   [`editors/zed/extension.toml`](../editors/zed/extension.toml).

   ```toml
   [oxyaml]
   submodule = "extensions/oxyaml"
   path = "editors/zed"
   version = "1.0.0"
   ```

Run `pnpm sort-extensions` in the registry checkout. The registry builds the extension from the
submodule's `editors/zed` directory. [Zed publishing guide](https://zed.dev/docs/extensions/publishing/publishing-guide)

## Wheel-backed pre-commit mirror

After each stable PyPI release, manually update the [pre-commit mirror](https://github.com/marwanvx/oxyaml-pre-commit).
Run `python3 update.py <version>` in the mirror to pin the wheel and update the example revision,
then run `pre-commit validate-manifest .pre-commit-hooks.yaml`. Commit the changes, tag the commit
`v<version>`, and push both the commit and the tag. Verify `pre-commit run oxyaml-check --all-files`
in a test project using that tag.

## Submitting to `microsoft/winget-pkgs`

Submit stable releases (not prereleases) after `install-smoke.yml` passes:

1. Generate the schema 1.10.0 manifests (`version`, `installer`, `defaultLocale`) from the published GitHub Release assets and their `.sha256` files:
   ```sh
   node tools/release/winget.mjs v1.0.0 path/to/winget-pkgs/manifests/m/marwanvx/oxyaml/1.0.0
   ```
2. On Windows, verify the manifests locally before opening a PR:
   ```powershell
   winget settings --enable LocalManifestFiles
   winget validate --manifest manifests/m/marwanvx/oxyaml/1.0.0
   winget install --manifest manifests/m/marwanvx/oxyaml/1.0.0 --accept-source-agreements --accept-package-agreements
   ```
3. Fork `microsoft/winget-pkgs`, commit the three generated YAML files (`marwanvx.oxyaml.yaml`, `marwanvx.oxyaml.installer.yaml`, `marwanvx.oxyaml.locale.en-US.yaml`) under `manifests/m/marwanvx/oxyaml/<version>/`, and open a pull request.
