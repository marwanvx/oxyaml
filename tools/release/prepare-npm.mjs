import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const [archive, destination] = process.argv.slice(2);
if (!archive || !destination) {
  throw new Error('Usage: node tools/release/prepare-npm.mjs <archive> <destination>');
}

mkdirSync(destination, { recursive: true });
execFileSync('tar', ['-xzf', archive, '--strip-components=1', '-C', destination], { stdio: 'inherit' });

const manifestPath = join(destination, 'package.json');
const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
const scopedName = '@marwanvx/oxyaml';
if (manifest.name === 'oxyaml') {
  const lockPath = join(destination, 'npm-shrinkwrap.json');
  const lock = JSON.parse(readFileSync(lockPath, 'utf8'));
  manifest.name = scopedName;
  lock.name = scopedName;
  lock.packages[''].name = scopedName;
  writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`);
  writeFileSync(lockPath, `${JSON.stringify(lock, null, 2)}\n`);
} else if (manifest.name !== scopedName) {
  throw new Error(`Unexpected npm package name: ${manifest.name}`);
}
