# Release process

Releases are built with `cargo-dist` (`dist-workspace.toml`) and `maturin` (`pyproject.toml`).

## Cutting a release

1. Update `workspace.package.version` in `Cargo.toml` and add the release notes to `CHANGELOG.md`.
2. Merge to `main` and confirm [`.github/workflows/ci.yml`](../.github/workflows/ci.yml) is green.
3. Push a version tag matching `Cargo.toml` (for example `v0.1.0-rc.1` for a prerelease or `v0.1.0` for a stable release):
   ```sh
   git tag v0.1.0-rc.1
   git push origin v0.1.0-rc.1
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

### [`.github/workflows/install-smoke.yml`](../.github/workflows/install-smoke.yml)

Runs automatically on `release: [published]` or manually via `workflow_dispatch` with a `tag` input across `ubuntu-latest`, `ubuntu-24.04-arm`, `macos-latest`, and `windows-latest`:

- `unix`: tests `oxyaml-installer.sh`, `oxyaml-npm-package.tar.gz`, `oxyaml.rb` on macOS, and attached `.whl` files via `pip install --no-index` (skips with a notice if no wheels are attached to the GitHub Release; never falls back to PyPI).
- `windows`: tests `oxyaml-installer.ps1`, `oxyaml-npm-package.tar.gz`, attached `.whl` files (same `--no-index` rule), and a generated `winget` manifest set.
- Each installer must pass `oxyaml --version` (matching the tag version) and `oxyaml check` on a YAML file with a syntax error (non-zero exit naming the error).

### [`.github/workflows/bench-gate.yml`](../.github/workflows/bench-gate.yml)

Runs on `v*` tags (and `workflow_dispatch`) to check five-run medians against the budgets in [docs/PLAN.md](PLAN.md#performance-budgets).

## Submitting to `microsoft/winget-pkgs`

Submit stable releases (not prereleases) after `install-smoke.yml` passes:

1. Generate the schema 1.10.0 manifests (`version`, `installer`, `defaultLocale`) from the published GitHub Release assets and their `.sha256` files:
   ```sh
   node tools/release/winget.mjs v0.1.0 path/to/winget-pkgs/manifests/m/marwanvx/oxyaml/0.1.0
   ```
2. On Windows, verify the manifests locally before opening a PR:
   ```powershell
   winget settings --enable LocalManifestFiles
   winget validate --manifest manifests/m/marwanvx/oxyaml/0.1.0
   winget install --manifest manifests/m/marwanvx/oxyaml/0.1.0 --accept-source-agreements --accept-package-agreements
   ```
3. Fork `microsoft/winget-pkgs`, commit the three generated YAML files (`marwanvx.oxyaml.yaml`, `marwanvx.oxyaml.installer.yaml`, `marwanvx.oxyaml.locale.en-US.yaml`) under `manifests/m/marwanvx/oxyaml/<version>/`, and open a pull request.
