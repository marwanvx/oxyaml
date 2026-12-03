// Run with a local Prettier 3.10.1 checkout: node tools/parity/prettier-yaml-fixtures.mjs /path/to/prettier
import fs from 'node:fs';
import path from 'node:path';

const [checkout, ...extra] = process.argv.slice(2);
if (!checkout || extra.length) throw new Error('expected a local Prettier checkout path');
const { version } = JSON.parse(fs.readFileSync(path.join(checkout, 'package.json'), 'utf8'));
if (version !== '3.10.1') throw new Error(`expected Prettier 3.10.1, got ${version}`);

const root = path.join(checkout, 'tests/format/yaml');
const outputDirectory = new URL('../../crates/oxyaml_ide/tests/fixtures/prettier-yaml/', import.meta.url);
const snapshotSuffix = '/__snapshots__/format.test.js.snap';
const snapshotFiles = fs.readdirSync(root, { recursive: true })
  .map((file) => file.split(path.sep).join('/'))
  .filter((file) => file.endsWith(snapshotSuffix))
  .sort();
if (!snapshotFiles.length) throw new Error(`no YAML snapshots in ${root}`);

const supported = new Set(['printWidth', 'tabWidth', 'singleQuote', 'bracketSpacing', 'proseWrap', 'trailingComma']);
const skipped = new Map();
const groups = new Map();

for (const file of snapshotFiles) {
  const group = file.slice(0, -snapshotSuffix.length);
  const source = fs.readFileSync(path.join(root, file), 'utf8');
  const entries = [...source.matchAll(/^exports\[`((?:\\[\\`$]|[^`\\])*)`\] = `\n((?:\\[\\`$]|[^`\\])*)\n`;$/gm)];
  if (!entries.length || entries.length !== [...source.matchAll(/^exports\[/gm)].length) {
    throw new Error(`unrecognized snapshot entry in ${file}`);
  }

  const cases = [];
  for (const [, escapedKey, escapedBody] of entries) {
    const key = decode(escapedKey);
    const named = /^(.*?)(?: - (\{.*\}))? format \d+$/.exec(key);
    if (!named) throw new Error(`unrecognized snapshot key in ${file}: ${key}`);
    const [, name, jsonOptions] = named;
    const body = decode(escapedBody);
    const sections = /^=+options=+\n([\s\S]*?)\n=+input=+\n([\s\S]*?)\n=+output=+\n([\s\S]*?)\n=+$/.exec(body);
    let options;
    let input;
    let output;
    if (sections) {
      const [, header, source, formatted] = sections;
      options = readOptions(header);
      input = source;
      output = formatted;
    } else {
      // Error snapshots contain only the diagnostic. The input and options come from the file and test name.
      if (!body.startsWith('"') || !body.endsWith('"') || name.startsWith('snippet: ')) {
        throw new Error(`missing input/output in ${file}: ${key}`);
      }
      options = JSON.parse(jsonOptions ?? '{}');
      input = fs.readFileSync(path.join(root, group, name), 'utf8');
      output = null;
    }

    // yls passes neither pragma option, objectWrap, useTabs, nor a filepath that triggers embedding.
    const exclusion = Object.keys(options).find((option) =>
      ['insertPragma', 'requirePragma', 'objectWrap', 'useTabs', 'embeddedLanguageFormatting'].includes(option),
    ) ?? (options.trailingComma === 'es5' ? 'trailingComma: es5' : undefined)
      ?? (/^(?:.*\/)?\.(?:prettier|stylelint|lintstaged)rc$/.test(name) ? 'embedded JSON' : undefined);
    if (exclusion) {
      skipped.set(exclusion, (skipped.get(exclusion) ?? 0) + 1);
      continue;
    }
    for (const option of Object.keys(options)) {
      if (!supported.has(option)) throw new Error(`unexpected option ${option} in ${file}: ${key}`);
    }
    cases.push({ name: key, options, input, output });
  }
  if (cases.length) groups.set(group, cases);
}

if (!groups.size) throw new Error('no reachable YAML snapshots');
fs.mkdirSync(outputDirectory, { recursive: true });
for (const [group, cases] of groups) {
  const filename = `${group.replaceAll('/', '--')}.json`;
  fs.writeFileSync(new URL(filename, outputDirectory), `${JSON.stringify(cases, null, 2)}\n`);
}
const total = [...groups.values()].reduce((sum, cases) => sum + cases.length, 0);
console.log(`Extracted ${total} cases from ${snapshotFiles.length} YAML snapshot files`);
for (const [reason, count] of skipped) console.log(`Skipped ${count} with ${reason}`);

function decode(template) {
  // Jest escapes template literals. Decode them without executing the snapshot as JavaScript.
  return template.replace(/\\([\\`$])/g, '$1');
}

function readOptions(header) {
  const options = {};
  for (const line of header.split('\n')) {
    const ruler = /^ +printWidth: (\d+)(?: \(default\))? \|$/.exec(line);
    if (ruler) {
      options.printWidth = Number(ruler[1]);
      continue;
    }
    const entry = /^(\w+): (.*)$/.exec(line);
    if (!entry) throw new Error(`unrecognized snapshot option: ${line}`);
    const [, name, value] = entry;
    if (name === 'parsers') {
      if (value !== '["yaml"]') throw new Error(`expected YAML-only parser, got ${value}`);
    } else {
      options[name] = JSON.parse(value);
    }
  }
  return options;
}
