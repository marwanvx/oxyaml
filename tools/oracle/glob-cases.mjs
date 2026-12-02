// Writes crates/oxyaml_resolver/tests/glob_cases.json: [pattern, uri, matches] from picomatch as yls calls it
// (pattern prefixed with "**/", noglobstar false). Run from the repo root: node tools/oracle/glob-cases.mjs
import { createRequire } from 'node:module';
import fs from 'node:fs';
const picomatch = createRequire(import.meta.url)('picomatch');
const patterns = [
  'a.yml', '*.yml', '*.y*ml', 'ci/*.yml', 'ci/**', 'ci/**/x.yml', '**/x.yml', '**', '*', '.ci/*.yml', '.github/workflows/*.yml',
  'a/b/c.yaml', 'a?.yml', '?.yml', 'a/?.yml', '{a,b}/x.yml', 'x.{yml,yaml}', '[ab]/x.yml', '[!a]/x.yml', 'a*b/c.yml', 'src/test/*/*.yaml',
  'data/schemastore/src/test/name/*', 'docker-compose*.yml', '**/a/**/b.yml', 'a/**', '*/x.yml', 'a{b,c,d}e.yml',
];
const paths = [
  'a.yml', 'x.yml', 'x.yaml', 'ci/x.yml', 'ci/sub/x.yml', 'ci/a/b/x.yml', 'a/b/c.yaml', 'a/b/c.yml', 'a1.yml', 'ab.yml', 'a/1.yml',
  'a/x.yml', 'b/x.yml', 'c/x.yml', 'aXb/c.yml', 'ab/c.yml', 'src/test/n/f.yaml', 'src/test/n/m/f.yaml', 'data/schemastore/src/test/name/f.yaml',
  'docker-compose.yml', 'docker-compose.override.yml', 'a/b.yml', 'a/z/b.yml', 'a/z/y/b.yml', 'a/.z/b.yml', '.ci/x.yml', 'w/.ci/x.yml',
  '.hidden/ci/x.yml', 'ci/.x.yml', '.x.yml', 'w/.x.yml', '.github/workflows/ci.yml', 'r/.github/workflows/ci.yml', 'abe.yml', 'ace.yml', 'ade.yml', 'afe.yml',
  'a b/x.yml', 'ci/.hidden/x.yml',
];
const prefixes = ['file:///', 'file:///work/repo/', 'file:///home/u/.cache/', 'file:///c%3A/Users/u/'];
const cases = [];
for (const p of patterns) {
  const isMatch = picomatch('**/' + p, { noglobstar: false });
  for (const prefix of prefixes) for (const s of paths) cases.push([p, prefix + s, isMatch(prefix + s)]);
}
fs.writeFileSync('crates/oxyaml_resolver/tests/glob_cases.json', JSON.stringify(cases) + '\n');
console.log(cases.length, 'cases,', cases.filter((c) => c[2]).length, 'matching');
