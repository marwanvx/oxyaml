// The corpus input sets shared by tools/parity/run.mjs and tools/syntax-diff/compare.mjs.
//   smoke | broken | unicode : the committed directories of that name
//   full                      : tools/corpus/data (fetched by `cargo xtask corpus`), minus the yaml-test-suite out.yaml files
//   yls                       : yls-tests, the YAML inputs harvested from yls's own test suite (tools/corpus/harvest-yls-tests.mjs)
//   all                       : smoke + broken + unicode + yls-tests
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const corpusRoot = path.dirname(fileURLToPath(import.meta.url));
export const SETS = ['smoke', 'broken', 'unicode', 'yls', 'full', 'all'];

function walk(dir) {
  if (!fs.existsSync(dir)) return [];
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = path.join(dir, e.name);
    return e.isDirectory() ? walk(p) : [p];
  });
}

/** Sorted corpus-relative paths (forward slashes) of the files in `set`. */
export function selectFiles(set) {
  const roots = { smoke: ['smoke'], broken: ['broken'], unicode: ['unicode'], yls: ['yls-tests'], full: ['data'], all: ['smoke', 'broken', 'unicode', 'yls-tests'] }[set];
  if (!roots) throw new Error('unknown set ' + set);
  return roots.flatMap((r) => walk(path.join(corpusRoot, r)))
    .filter((p) => /\.ya?ml$/.test(p) && !(set === 'full' && path.basename(p) === 'out.yaml'))
    .map((p) => path.relative(corpusRoot, p).split(path.sep).join('/'))
    .sort();
}
