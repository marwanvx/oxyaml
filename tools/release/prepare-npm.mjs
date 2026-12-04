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

// The runner's Expand-Archive can call a ZipFile overload missing in Windows PowerShell.
// cargo-dist 0.34 already creates an empty destination, so two arguments suffice.
const installerPath = join(destination, 'binary-install.js');
const installer = readFileSync(installerPath, 'utf8');
const originalExtractor = [
  '                    "-Command",',
  '                    `& {',
  '                        param([string]$LiteralPath, [string]$DestinationPath)',
  '                        Expand-Archive -LiteralPath $LiteralPath -DestinationPath $DestinationPath -Force',
  '                    }`,',
  '                    tempFile,',
  '                    this.installDirectory,',
  '                  ]);',
].join('\n');
const fixedExtractor = `                    "-Command",
                    "$ErrorActionPreference = 'Stop'; " +
                      "Add-Type -AssemblyName System.IO.Compression.FileSystem; " +
                      "[IO.Compression.ZipFile]::ExtractToDirectory($env:OXYAML_ARCHIVE, $env:OXYAML_EXTRACT_DIR)",
                  ], {
                    env: { ...process.env, OXYAML_ARCHIVE: tempFile, OXYAML_EXTRACT_DIR: this.installDirectory },
                  });`;
if (installer.includes(originalExtractor)) {
  writeFileSync(installerPath, installer.replace(originalExtractor, () => fixedExtractor));
}
