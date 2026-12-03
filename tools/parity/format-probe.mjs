// Run from the repository root. See docs/notes/m4-format-probe.md for the build and results.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { corpusRoot, SETS, selectFiles } from '../corpus/sets.mjs';
import { format } from '../oracle/node_modules/prettier/standalone.mjs';
import * as yaml from '../oracle/node_modules/prettier/plugins/yaml.mjs';
import * as estree from '../oracle/node_modules/prettier/plugins/estree.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const out = path.join(here, 'out/format-probe');
const oraclePackage = JSON.parse(fs.readFileSync(new URL('../oracle/node_modules/prettier/package.json', import.meta.url)));
if (oraclePackage.version !== '3.10.1') throw new Error(`expected Prettier 3.10.1, got ${oraclePackage.version}`);
const defaults = {
  tabWidth: 2, printWidth: 80, singleQuote: false, bracketSpacing: true,
  proseWrap: 'preserve', trailingComma: 'all',
};
const variants = {
  default: {},
  singleQuote: { singleQuote: true },
  bracketSpacing: { bracketSpacing: false },
  proseWrap: { proseWrap: 'always' },
  printWidth: { printWidth: 40 },
  trailingComma: { trailingComma: 'none' },
  custom: { tabWidth: 4, printWidth: 40, singleQuote: true, bracketSpacing: false, proseWrap: 'always', trailingComma: 'none' },
};
const [binary, set, variant, ...extra] = process.argv.slice(2);
if (!binary || (set && !SETS.includes(set)) || (variant && !Object.hasOwn(variants, variant)) || extra.length) {
  throw new Error('usage: node tools/parity/format-probe.mjs <probe-binary|--expected-only> [set] [variant]');
}
const groups = Object.fromEntries((set ? [set] : SETS).map((name) => [name, selectFiles(name)]));
for (const [name, files] of Object.entries(groups)) {
  if (!files.length) throw new Error(`empty corpus set: ${name}`);
}
const paths = [...new Set(Object.values(groups).flat())].sort();
const recordingRoot = path.join(here, 'recorded/formatting');
const inputs = paths.map((rel) => ({
  rel,
  source: fs.readFileSync(path.join(corpusRoot, rel), 'utf8'),
  recorded: JSON.parse(fs.readFileSync(path.join(recordingRoot, `${rel}.json`), 'utf8')),
}));
const expectedOnly = binary === '--expected-only';
const syntaxErrors = expectedOnly ? [] : runProbe(['--syntax-errors', corpusRoot])
  .map((codes) => codes ? codes.split(',') : []);

for (const name of variant ? [variant] : Object.keys(variants)) {
  const options = { ...defaults, ...variants[name] };
  const run = path.join(out, set ?? 'sets', name);
  const expectedDir = path.join(run, 'expected');
  const actualDir = path.join(run, 'actual');
  const rows = new Map();
  for (const { rel, source, recorded } of inputs) {
    let expected;
    let prettierError;
    const start = performance.now();
    try {
      expected = await format(source, { ...options, parser: 'yaml', plugins: [yaml, estree] });
    } catch (error) {
      prettierError = error;
      expected = source;
    }
    const prettierMs = performance.now() - start;
    dump(expectedDir, rel, expected);
    const recordedValue = recorded[name];
    let recordMatches;
    if (recordedValue !== undefined) {
      const comparable = expected === source ? 'no-edit' : rel.startsWith('data/')
        ? `n=1 b=${Buffer.byteLength(expected)} sha256=${createHash('sha256').update(expected).digest('hex')}`
        : expected;
      recordMatches = comparable === recordedValue;
    }
    rows.set(rel, {
      path: rel,
      prettierMs,
      prettierError: prettierError && `${prettierError.name}: ${prettierError.message.split('\n')[0]}`,
      recordMatches,
    });
  }

  if (!expectedOnly) {
    const { tabWidth, printWidth, singleQuote, bracketSpacing, proseWrap, trailingComma } = options;
    const statuses = runProbe([corpusRoot, actualDir, ...[
      tabWidth, printWidth, singleQuote, bracketSpacing, proseWrap, trailingComma,
    ].map(String)]);
    for (const [index, { rel, source }] of inputs.entries()) {
      const [status, nanos] = statuses[index].split('\t');
      const rustMs = Number(nanos) / 1e6;
      if (!['changed', 'unchanged', 'syntax-error', 'panic'].includes(status) || !Number.isFinite(rustMs)) {
        throw new Error(`invalid probe result: ${statuses[index]}`);
      }
      const actual = status === 'changed' ? fs.readFileSync(path.join(actualDir, rel)) : Buffer.from(source);
      if (status !== 'changed') dump(actualDir, rel, actual);
      const expected = fs.readFileSync(path.join(expectedDir, rel));
      const row = rows.get(rel);
      row.status = status;
      row.rustMs = rustMs;
      row.match = status !== 'panic' && actual.equals(expected);
      // A known-invalid input gets no edit in the replay. Keep the unguarded score and status above.
      row.guardedMatch = row.match || Boolean(row.prettierError);
      row.oxyamlSyntaxErrors = syntaxErrors[index];
      const sourceMatches = expected.equals(Buffer.from(source));
      row.localGuardedMatch = row.oxyamlSyntaxErrors.length ? sourceMatches : row.match;
      row.localGuardedWithoutDuplicateKeysMatch = row.oxyamlSyntaxErrors.some((code) => code !== 'DUPLICATE_KEY')
        ? sourceMatches : row.match;
    }
  }

  const sets = Object.fromEntries(Object.entries(groups).map(([group, files]) => {
    const results = files.map((rel) => rows.get(rel));
    const count = (predicate) => results.filter(predicate).length;
    const time = (field) => Math.round(results.reduce((sum, row) => sum + row[field], 0) * 100) / 100;
    return [group, {
      total: files.length,
      prettierMs: time('prettierMs'),
      prettierRejected: count((r) => r.prettierError),
      recordingDisagreements: count((r) => r.recordMatches === false),
      ...(!expectedOnly ? {
        rustMs: time('rustMs'),
        matches: count((r) => r.match), guardedMatches: count((r) => r.guardedMatch),
        localGuardedMatches: count((r) => r.localGuardedMatch),
        localGuardedWithoutDuplicateKeysMatches: count((r) => r.localGuardedWithoutDuplicateKeysMatch),
        oxyamlOnlyRejected: count((r) => !r.prettierError && r.oxyamlSyntaxErrors.length),
        prettierOnlyRejected: count((r) => r.prettierError && !r.oxyamlSyntaxErrors.length),
        changedOnRejection: count((r) => r.prettierError && r.status === 'changed'),
        rustRejected: count((r) => r.status === 'syntax-error'),
        panics: count((r) => r.status === 'panic'),
      } : {}),
    }];
  }));
  const summary = { variant: name, sets };
  fs.writeFileSync(path.join(run, 'summary.json'), `${JSON.stringify(summary, null, 2)}\n`);
  fs.writeFileSync(path.join(run, 'files.json'), `${JSON.stringify([...rows.values()], null, 2)}\n`);
  console.log(JSON.stringify(summary));
}

function runProbe(args) {
  const result = spawnSync(path.resolve(binary), args, {
    input: `${paths.join('\0')}\0`, encoding: 'utf8', stdio: ['pipe', 'pipe', 'inherit'], timeout: 120_000,
  });
  if (result.error || result.status !== 0) throw result.error ?? new Error(`probe failed: ${result.signal ?? result.status}`);
  const lines = result.stdout.split('\n');
  if (lines.pop() !== '' || lines.length !== paths.length) throw new Error('invalid probe results');
  return lines;
}

function dump(directory, relative, text) {
  const destination = path.join(directory, relative);
  fs.mkdirSync(path.dirname(destination), { recursive: true });
  fs.writeFileSync(destination, text);
}
