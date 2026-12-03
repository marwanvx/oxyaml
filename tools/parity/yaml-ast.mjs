// cargo build --release -p oxyaml_ide --example yaml_ast
// node tools/parity/yaml-ast.mjs target/release/examples/yaml_ast [set] [--transforms-only]
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { runInThisContext } from 'node:vm';
import { corpusRoot, SETS, selectFiles } from '../corpus/sets.mjs';

const require = createRequire(import.meta.url);
const oracle = '../oracle/node_modules/prettier';
const [binary, ...options] = process.argv.slice(2);
const phase = options.includes('--transforms-only');
const [set, ...extra] = options.filter((option) => option !== '--transforms-only');
if (!binary || (set && !SETS.includes(set)) || extra.length) {
  throw new Error('usage: node tools/parity/yaml-ast.mjs <yaml_ast> [set] [--transforms-only]');
}
fs.accessSync(binary, fs.constants.X_OK);
const { version } = require(oracle + '/package.json');
if (version !== '3.10.1') throw new Error(`expected Prettier 3.10.1, got ${version}`);
const parse = phase ? transformParser() : require(oracle + '/plugins/yaml.js').parsers.yaml.parse;
const slots = new Set(['comments', 'leadingComments', 'middleComments', 'indicatorComment', 'trailingComment', 'endComments']);

for (const name of set ? [set] : ['all', 'full']) {
  const files = selectFiles(name);
  if (!files.length) throw new Error(`empty corpus set: ${name}`);
  const summary = { set: name, phase: phase ? 'transforms' : 'plugin', total: files.length, accepted: 0,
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
        const difference = firstDifference(expected, actual);
        if (difference) report({ file: relative, ...difference });
        else summary.equal++;
      }
    }
  }
  console.log(JSON.stringify(summary));
  if (differences) process.exitCode = 1;
}

// The published wrapper always attaches comments and updates positions. Run the exact same
// pinned parser in memory with just those two calls disabled when checking M4 1.1b.2.
function transformParser() {
  const file = require.resolve(oracle + '/plugins/yaml.js');
  const source = fs.readFileSync(file, 'utf8');
  const calls = 'return vr(u),Vs(u),u}';
  if (source.split(calls).length !== 2) throw new Error('expected exactly one Prettier attachment call site');
  const mod = { exports: {} };
  const load = runInThisContext(`(function(module, exports, require) {${source.replace(calls, 'return u}') }\n})`, { filename: file });
  load(mod, mod.exports, createRequire(file));
  return mod.exports.parsers.yaml.parse;
}

function firstDifference(expected, actual, at = '$', kind) {
  if (expected === actual) return;
  if (expected && actual && typeof expected === 'object' && typeof actual === 'object' &&
      Array.isArray(expected) === Array.isArray(actual)) {
    const nodeKind = expected.type ?? kind;
    for (const key of Object.keys(expected)) {
      if (slots.has(key)) continue;
      const diff = firstDifference(expected[key], actual[key], `${at}.${key}`, nodeKind);
      if (diff) return diff;
    }
    for (const key of Object.keys(actual)) {
      if (!slots.has(key) && !Object.hasOwn(expected, key)) {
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
