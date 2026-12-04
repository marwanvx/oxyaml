import { execFileSync } from 'node:child_process';
import { repoFile } from './project.mjs';

const manifestVersion = (manifest) => manifest.match(/^\[workspace\.package\]\s*\nversion = "([^"]+)"/m)?.[1];
const cargoVersion = manifestVersion(repoFile('Cargo.toml'));
if (!cargoVersion) throw new Error('Missing workspace version in Cargo.toml');

async function github(path) {
  try {
    const headers = { Accept: 'application/vnd.github+json' };
    if (process.env.GH_TOKEN) headers.Authorization = `Bearer ${process.env.GH_TOKEN}`;
    const response = await fetch(`https://api.github.com/repos/marwanvx/oxyaml${path}`, {
      headers, signal: AbortSignal.timeout(4500),
    });
    if (response.ok) return await response.json();
  } catch {
    // Builds remain reproducible when GitHub is unavailable.
  }
}

const [project, release] = await Promise.all([github(''), github('/releases/latest')]);
export const stars = Number.isInteger(project?.stargazers_count) && project.stargazers_count >= 10
  ? project.stargazers_count : undefined;

function publishedVersion(tag) {
  try {
    // The main branch can bump Cargo.toml before the matching release is published.
    tag ??= execFileSync('git', ['tag', '--list', 'v[0-9]*', '--sort=-version:refname'], { encoding: 'utf8' })
      .split('\n').find((candidate) => /^v\d+\.\d+\.\d+$/.test(candidate));
    if (!/^v\d+\.\d+\.\d+$/.test(tag) || tag === `v${cargoVersion}`) return cargoVersion;
    const manifest = execFileSync('git', ['show', `refs/tags/${tag}:Cargo.toml`], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
    return manifestVersion(manifest) ?? tag.slice(1);
  } catch {
    return /^v\d+\.\d+\.\d+$/.test(tag) ? tag.slice(1) : cargoVersion;
  }
}

export const version = publishedVersion(release?.tag_name);
