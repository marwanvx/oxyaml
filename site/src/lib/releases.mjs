import { repoFile } from './project.mjs';

const cargoVersion = repoFile('Cargo.toml').match(/^\[workspace\.package\]\s*\nversion = "([^"]+)"/m)?.[1];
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
export const stars = Number.isInteger(project?.stargazers_count) ? project.stargazers_count : undefined;
export const version = /^v?\d+\.\d+\.\d+$/.test(release?.tag_name) ? release.tag_name.replace(/^v/, '') : cargoVersion;
