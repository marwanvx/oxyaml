#!/usr/bin/env node
// Generates WinGet 1.10.0 manifests (version, installer, defaultLocale) from GitHub release assets.
// Usage:
//   node tools/release/winget.mjs <tag> [outdir]
//   node tools/release/winget.mjs --fixture <path> <tag> [outdir]
//   node tools/release/winget.mjs --self-test

import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

const DEFAULT_REPO = 'marwanvx/oxyaml';
const PACKAGE_ID = 'marwanvx.oxyaml';
const SCHEMA_VERSION = '1.10.0';
const DEFAULT_LOCALE = 'en-US';
const FIXTURE_URL = new URL('./fixtures/release.json', import.meta.url);

const TARGETS = [
  { arch: 'x64', asset: 'oxyaml-x86_64-pc-windows-msvc.zip' },
  { arch: 'arm64', asset: 'oxyaml-aarch64-pc-windows-msvc.zip' },
];

function normalizeVersion(tag) {
  const version = tag.replace(/^oxyaml-/, '').replace(/^v/, '');
  if (!version || /[\\/:*?"<>|]/.test(version)) {
    throw new Error(`invalid release tag for winget version: ${tag}`);
  }
  return version;
}

function parseSha256(text, assetName) {
  const match = /^([a-fA-F0-9]{64})(?:\s|$)/.exec(text.trim());
  if (!match) {
    throw new Error(`invalid sha256 content for ${assetName}: ${JSON.stringify(text.trim())}`);
  }
  return match[1].toUpperCase();
}

function githubHeaders() {
  const headers = {
    Accept: 'application/vnd.github+json',
    'User-Agent': 'oxyaml-winget',
  };
  const token = process.env.GH_TOKEN || process.env.GITHUB_TOKEN;
  if (token) {
    headers.Authorization = `Bearer ${token}`;
  }
  return headers;
}

async function fetchText(url, headers = { 'User-Agent': 'oxyaml-winget' }) {
  const response = await fetch(url, { headers });
  if (!response.ok) {
    throw new Error(`GET ${url} failed: ${response.status} ${response.statusText}`);
  }
  return response.text();
}

async function resolveInstallers(release, tag, readChecksum) {
  const assets = new Map((release.assets ?? []).map((asset) => [asset.name, asset]));
  const installers = [];
  for (const { arch, asset } of TARGETS) {
    const zipAsset = assets.get(asset);
    const shaAsset = assets.get(`${asset}.sha256`);
    if (!zipAsset?.browser_download_url) {
      throw new Error(`release ${tag} is missing asset ${asset}`);
    }
    if (!shaAsset?.browser_download_url) {
      throw new Error(`release ${tag} is missing checksum asset ${asset}.sha256`);
    }
    const shaText = await readChecksum(shaAsset);
    installers.push({
      arch,
      url: zipAsset.browser_download_url,
      sha256: parseSha256(shaText, shaAsset.name),
    });
  }
  return installers;
}

function renderManifests({ tag, version, repo, installers }) {
  const repoUrl = `https://github.com/${repo}`;
  const owner = repo.split('/', 1)[0];

  const versionYaml = [
    `# yaml-language-server: $schema=https://aka.ms/winget-manifest.version.${SCHEMA_VERSION}.schema.json`,
    '',
    `PackageIdentifier: ${PACKAGE_ID}`,
    `PackageVersion: ${version}`,
    `DefaultLocale: ${DEFAULT_LOCALE}`,
    'ManifestType: version',
    `ManifestVersion: ${SCHEMA_VERSION}`,
    '',
  ].join('\n');

  const installerEntries = installers.flatMap(({ arch, url, sha256 }) => [
    `  - Architecture: ${arch}`,
    `    InstallerUrl: ${url}`,
    `    InstallerSha256: ${sha256}`,
  ]);

  const installerYaml = [
    `# yaml-language-server: $schema=https://aka.ms/winget-manifest.installer.${SCHEMA_VERSION}.schema.json`,
    '',
    `PackageIdentifier: ${PACKAGE_ID}`,
    `PackageVersion: ${version}`,
    'InstallerType: zip',
    'NestedInstallerType: portable',
    'NestedInstallerFiles:',
    '  - RelativeFilePath: oxyaml.exe',
    '    PortableCommandAlias: oxyaml',
    'Installers:',
    ...installerEntries,
    'ManifestType: installer',
    `ManifestVersion: ${SCHEMA_VERSION}`,
    '',
  ].join('\n');

  const localeYaml = [
    `# yaml-language-server: $schema=https://aka.ms/winget-manifest.defaultLocale.${SCHEMA_VERSION}.schema.json`,
    '',
    `PackageIdentifier: ${PACKAGE_ID}`,
    `PackageVersion: ${version}`,
    `PackageLocale: ${DEFAULT_LOCALE}`,
    `Publisher: ${owner}`,
    `PublisherUrl: https://github.com/${owner}`,
    `PublisherSupportUrl: ${repoUrl}/issues`,
    'PackageName: oxyaml',
    `PackageUrl: ${repoUrl}`,
    'License: MIT OR Apache-2.0',
    `LicenseUrl: ${repoUrl}/blob/${tag}/LICENSE-MIT`,
    'ShortDescription: A fast YAML language server and schema checker',
    'Tags:',
    '  - yaml',
    '  - lsp',
    '  - language-server',
    '  - json-schema',
    '  - linter',
    `ReleaseNotesUrl: ${repoUrl}/releases/tag/${tag}`,
    'ManifestType: defaultLocale',
    `ManifestVersion: ${SCHEMA_VERSION}`,
    '',
  ].join('\n');

  return {
    [`${PACKAGE_ID}.yaml`]: versionYaml,
    [`${PACKAGE_ID}.installer.yaml`]: installerYaml,
    [`${PACKAGE_ID}.locale.${DEFAULT_LOCALE}.yaml`]: localeYaml,
  };
}

async function loadFromFixture(fixturePath, tag) {
  const release = JSON.parse(fs.readFileSync(fixturePath, 'utf8'));
  if (release.tag_name && release.tag_name !== tag) {
    throw new Error(`fixture tag ${release.tag_name} does not match requested tag ${tag}`);
  }
  return {
    release,
    readChecksum: async (asset) => {
      if (typeof asset.content !== 'string') {
        throw new Error(`fixture checksum asset ${asset.name} is missing inline content`);
      }
      return asset.content;
    },
  };
}

async function loadFromGithub(repo, tag) {
  const url = `https://api.github.com/repos/${repo}/releases/tags/${encodeURIComponent(tag)}`;
  const release = JSON.parse(await fetchText(url, githubHeaders()));
  return {
    release,
    readChecksum: async (asset) => fetchText(asset.browser_download_url),
  };
}

async function generate({ tag, outdir, repo, fixture }) {
  const version = normalizeVersion(tag);
  const { release, readChecksum } = fixture
    ? await loadFromFixture(fixture, tag)
    : await loadFromGithub(repo, tag);
  const installers = await resolveInstallers(release, tag, readChecksum);
  const manifests = renderManifests({ tag, version, repo, installers });
  const targetDir = outdir ?? path.join('target', 'winget', version);
  fs.mkdirSync(targetDir, { recursive: true });
  for (const [name, content] of Object.entries(manifests)) {
    fs.writeFileSync(path.join(targetDir, name), content, 'utf8');
  }
  return { targetDir, manifests };
}

async function selfTest() {
  const fixturePath = fileURLToPath(FIXTURE_URL);
  const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'oxyaml-winget-test-'));
  try {
    const outdir = path.join(tempDir, 'out');
    const { manifests } = await generate({
      tag: 'v0.1.0-rc.1',
      outdir,
      repo: DEFAULT_REPO,
      fixture: fixturePath,
    });

    assert.equal(Object.keys(manifests).length, 3);
    const versionText = fs.readFileSync(path.join(outdir, `${PACKAGE_ID}.yaml`), 'utf8');
    const installerText = fs.readFileSync(path.join(outdir, `${PACKAGE_ID}.installer.yaml`), 'utf8');
    const localeText = fs.readFileSync(path.join(outdir, `${PACKAGE_ID}.locale.${DEFAULT_LOCALE}.yaml`), 'utf8');

    assert.match(versionText, /PackageIdentifier: marwanvx\.oxyaml/);
    assert.match(versionText, /PackageVersion: 0\.1\.0-rc\.1/);
    assert.match(versionText, /ManifestVersion: 1\.10\.0/);

    assert.match(installerText, /InstallerType: zip/);
    assert.match(installerText, /NestedInstallerType: portable/);
    assert.match(installerText, /RelativeFilePath: oxyaml\.exe/);
    assert.match(installerText, /Architecture: x64/);
    assert.match(installerText, /Architecture: arm64/);
    assert.match(
      installerText,
      /InstallerSha256: 0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF/,
    );
    assert.match(
      installerText,
      /InstallerSha256: FEDCBA9876543210FEDCBA9876543210FEDCBA9876543210FEDCBA9876543210/,
    );

    assert.match(localeText, /ManifestType: defaultLocale/);
    assert.match(localeText, /License: MIT OR Apache-2\.0/);
    assert.match(localeText, /ReleaseNotesUrl: https:\/\/github\.com\/marwanvx\/oxyaml\/releases\/tag\/v0\.1\.0-rc\.1/);

    const badFixture = path.join(tempDir, 'missing.json');
    const fixtureData = JSON.parse(fs.readFileSync(fixturePath, 'utf8'));
    fs.writeFileSync(
      badFixture,
      JSON.stringify({ tag_name: 'v0.1.0-rc.1', assets: fixtureData.assets.slice(0, 2) }),
    );
    await assert.rejects(
      generate({ tag: 'v0.1.0-rc.1', outdir, repo: DEFAULT_REPO, fixture: badFixture }),
      /oxyaml-aarch64-pc-windows-msvc\.zip/,
    );

    assert.throws(() => parseSha256('not-a-hash', 'x.sha256'), /invalid sha256/);
    console.log('self-test: ok');
  } finally {
    fs.rmSync(tempDir, { recursive: true, force: true });
  }
}

async function main() {
  const { values, positionals } = parseArgs({
    options: {
      repo: { type: 'string', default: DEFAULT_REPO },
      fixture: { type: 'string' },
      'self-test': { type: 'boolean', default: false },
      help: { type: 'boolean', short: 'h', default: false },
    },
    allowPositionals: true,
  });

  if (values.help) {
    console.log('Usage: node tools/release/winget.mjs [--repo owner/repo] [--fixture path] <tag> [outdir]');
    console.log('       node tools/release/winget.mjs --self-test');
    return;
  }

  if (values['self-test']) {
    await selfTest();
    return;
  }

  const [tag, outdir] = positionals;
  if (!tag) {
    throw new Error('missing <tag> argument (run with --help for usage)');
  }

  const { targetDir } = await generate({
    tag,
    outdir,
    repo: values.repo,
    fixture: values.fixture,
  });
  console.log(`wrote winget manifests to ${targetDir}`);
}

main().catch((error) => {
  console.error(`winget.mjs: ${error.message}`);
  process.exit(1);
});
