// cargo build --release -p oxyaml_ide --example yaml_ast
// node tools/parity/yaml-ast.mjs target/release/examples/yaml_ast [set]
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { corpusRoot, SETS, selectFiles } from '../corpus/sets.mjs';

const require = createRequire(import.meta.url);
const oracle = '../oracle/node_modules/prettier';
const [binary, set, ...extra] = process.argv.slice(2);
if (!binary || (set && !SETS.includes(set)) || extra.length) {
  throw new Error('usage: node tools/parity/yaml-ast.mjs <yaml_ast> [set]');
}
fs.accessSync(binary, fs.constants.X_OK);
const { version } = require(oracle + '/package.json');
if (version !== '3.10.1') throw new Error(`expected Prettier 3.10.1, got ${version}`);
const parse = require(oracle + '/plugins/yaml.js').parsers.yaml.parse;

for (const name of set ? [set] : ['all', 'full']) {
  const files = selectFiles(name);
  if (!files.length) throw new Error(`empty corpus set: ${name}`);
  const summary = { set: name, total: files.length, accepted: 0,
    equal: 0, rejected: 0, rustOnlyRejected: 0, prettierOnlyRejected: 0 };
  let differences = 0;
  const report = (row) => {
    differences++;
    console.log(JSON.stringify(row));
  };
  for (const relative of files) {
    const file = path.join(corpusRoot, relative);
    let expected;
    let rejection;
    try {
      expected = parse(fs.readFileSync(file, 'utf8'));
    } catch (error) {
      rejection = error.message.split('\n')[0];
    }
    const result = spawnSync(path.resolve(binary), [file], { encoding: 'utf8', timeout: 30_000, maxBuffer: 128 << 20 });
    if (result.error || result.status !== 0) {
      throw result.error ?? new Error(`${relative}: probe failed (${result.signal ?? result.status})\n${result.stderr}`);
    }
    const actual = JSON.parse(result.stdout);
    if (rejection) {
      if (actual.error) summary.rejected++;
      else {
        summary.prettierOnlyRejected++;
        report({ file: relative, prettier: rejection });
      }
    } else {
      summary.accepted++;
      if (actual.error) {
        summary.rustOnlyRejected++;
        report({ file: relative, rust: actual.error });
      } else {
        // The published Prettier wrapper deletes the root's extraction list.
        delete actual.comments;
        const difference = firstDifference(expected, actual);
        if (difference) report({ file: relative, ...difference });
        else summary.equal++;
      }
    }
  }
  console.log(JSON.stringify(summary));
  if (differences) process.exitCode = 1;
}

function firstDifference(expected, actual, at = '$', kind) {
  if (expected === actual) return;
  if (expected && actual && typeof expected === 'object' && typeof actual === 'object' &&
      Array.isArray(expected) === Array.isArray(actual)) {
    const nodeKind = expected.type ?? kind;
    for (const key of Object.keys(expected)) {
      const diff = firstDifference(expected[key], actual[key], `${at}.${key}`, nodeKind);
      if (diff) return diff;
    }
    for (const key of Object.keys(actual)) {
      if (!Object.hasOwn(expected, key)) {
        return { at: `${at}.${key}`, kind: nodeKind, expected: '<missing>', actual: brief(actual[key]) };
      }
    }
  } else {
    return { at, kind, expected: brief(expected), actual: brief(actual) };
  }
}

function brief(value) {
  if (value === undefined) return '<missing>';
  const json = JSON.stringify(value);
  return json.length > 200 ? json.slice(0, 200) + '…' : json;
}
