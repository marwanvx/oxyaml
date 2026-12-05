# Release process

Releases are built with `cargo-dist` (`dist-workspace.toml`) and `maturin` (`pyproject.toml`).

## Cutting a release

1. On a release branch, run `cargo xtask release X.Y.Z` to update the workspace version,
   internal crate dependency pins, and other release pins. Fill in the new entries in
   `CHANGELOG.md` and `editors/vscode/CHANGELOG.md`.
2. Commit the changes, push the branch, and open a PR against `main`.
3. Merge the PR and confirm [CI](../.github/workflows/ci.yml) passes on the merged commit.
4. Tag that commit and push the tag.

   ```sh
   git tag vX.Y.Z <merged-release-commit>
   git push origin vX.Y.Z
   ```

## Release bot setup

Add `RELEASE_BOT_TOKEN` as a repository secret. Use a classic GitHub personal access token
owned by `marwanvx` with the `public_repo` and `workflow` scopes. WinGet submission uses
[the `marwanvx/winget-pkgs` fork](https://github.com/marwanvx/winget-pkgs) of
`microsoft/winget-pkgs`. If the secret is unset, both follow-ups log a warning and skip.

## Workflows and jobs

### [`.github/workflows/release.yml`](../.github/workflows/release.yml)

- `plan`: runs `dist host --steps=create --tag=<tag>` on tag pushes (or `dist plan` on pull requests and `workflow_dispatch`), outputting the build matrix and `announcement_is_prerelease`.
- `build-local-artifacts`: compiles the eight release targets in `dist-workspace.toml`, packages archives and `.sha256` checksums, and creates GitHub artifact attestations.
- `build-global-artifacts`: generates `oxyaml-installer.sh`, `oxyaml-installer.ps1`, `oxyaml.rb`, `oxyaml-npm-package.tar.gz`, `source.tar.gz`, and `sha256.sum`.
- `build-wheels` ([`build-wheels.yml`](../.github/workflows/build-wheels.yml)): builds PyPI wheels for all eight targets using `PyO3/maturin-action` (`bindings = "bin"`).
- `host`: uploads the `cargo-dist` artifacts and creates the GitHub Release with `gh release create`.
- `publish-pypi`: uploads the built wheels to PyPI via Trusted Publishing (`pypa/gh-action-pypi-publish`). Skipped when `announcement_is_prerelease` is true.
- `announce`: post-release job that runs once `host` finishes.
- On tag pushes, `dispatch-follow-ups` waits for `announce`, moves the major action tag (such as `v1`) to the stable release commit, then starts install smoke tests for every release and registry publishing and Docker image builds for stable releases.
- For stable releases, `publish-pre-commit` copies, commits, and tags the hook mirror after PyPI publishing succeeds.
- For stable releases, `publish-winget` submits the generated `marwanvx.oxyaml` manifests with [Komac](https://github.com/russellbanks/Komac). While the first "New package" PR is still open it skips, so each release does not open another one.

### [`.github/workflows/install-smoke.yml`](../.github/workflows/install-smoke.yml)

Starts on dispatch from `release.yml` or on manual dispatch with a `tag` input.
It tests installs across `ubuntu-latest`, `ubuntu-24.04-arm`, `macos-latest`, and `windows-latest`.

- `unix`: tests `oxyaml-installer.sh`, `@marwanvx/oxyaml` packed from the release asset, `oxyaml.rb` from a local tap on macOS, and attached `.whl` files via `pip install --no-index` (skips with a notice if no wheels are attached to the GitHub Release; never falls back to PyPI).
- `windows`: tests `oxyaml-installer.ps1`, the same scoped npm package, attached `.whl` files (same `--no-index` rule), and a generated `winget` manifest set.
- The `action (v1)` job runs the local action with `version: v1` and checks that it installs the release binary with the cache disabled.
- Each installer must pass `oxyaml --version` (matching the tag version) and `oxyaml check` on a YAML file with a syntax error (non-zero exit naming the error).

### [`.github/workflows/bench-gate.yml`](../.github/workflows/bench-gate.yml)

Runs on `v*` tags (and `workflow_dispatch`) to check five-run medians against the budgets in [docs/benchmarks.md](benchmarks.md#performance-budgets).

### [`.github/workflows/publish.yml`](../.github/workflows/publish.yml)

Starts on dispatch from `release.yml` for a stable release, or on manual dispatch with a `tag`.
It publishes to the VS Code Marketplace and Open VSX (one VSIX per platform, built from the release binaries), npm
(`@marwanvx/oxyaml` from `oxyaml-npm-package.tar.gz`), the Homebrew tap (`oxyaml.rb` pushed to `<owner>/homebrew-tap`),
and crates.io (the binary crate and its six internal crates in dependency order).
The npm job applies the scope to legacy release assets, fixes Windows extraction in the generated installer, and publishes the package publicly.
Install with `npm install -g @marwanvx/oxyaml` and run `oxyaml`.
The VSIX files are also attached to the release. The VS Code Marketplace uses
[GitHub Actions Trusted Publishing](https://code.visualstudio.com/api/working-with-extensions/publishing-extension#publish-with-github-actions-and-trusted-publishing)
with a policy for `marwanvx/oxyaml` and `publish.yml`. Repository secrets are `OVSX_PAT`, `NPM_TOKEN` and
`HOMEBREW_TAP_TOKEN` (fine-grained token with Contents read/write on the tap repository).
PyPI uses Trusted Publishing from `release.yml`.

### [`.github/workflows/docker.yml`](../.github/workflows/docker.yml)

Starts on dispatch from `release.yml` for a stable release, or on manual dispatch with a `tag` input.
It downloads and SHA-256-verifies the `cargo-dist` `x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl`
release archives (without recompiling), builds a multi-arch (`linux/amd64`, `linux/arm64`) non-root image on
`gcr.io/distroless/static:nonroot`, pushes `ghcr.io/marwanvx/oxyaml` tagged with `X.Y.Z`, `X.Y`, `X`, and `latest`
(stable releases only) along with provenance and SBOM attestations, and smoke-tests `--version`, invalid YAML,
and SchemaStore HTTPS fetching on `linux/amd64`.

Set the repository secret `CARGO_REGISTRY_TOKEN` to a crates.io token that can publish new crates
for the first crates.io release. The job checks out the selected release tag, so the first publish
requires a stable tag with the publishable manifests. It warns and skips if the secret is unset
and skips versions that already exist on crates.io. The first run may pause between crates to
respect the [crates.io rate limits](https://crates.io/docs/rate-limits). After each crate's first publish,
[crates.io Trusted Publishing](https://crates.io/docs/trusted-publishing) can replace the token.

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
   version = "X.Y.Z"
   ```

Run `pnpm sort-extensions` in the registry checkout. The registry builds the extension from the
submodule's `editors/zed` directory. [Zed publishing guide](https://zed.dev/docs/extensions/publishing/publishing-guide)
