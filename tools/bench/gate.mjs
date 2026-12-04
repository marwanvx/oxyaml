// Compares five-session LSP medians with the performance budgets in docs/benchmarks.md.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

const defaultPlan = new URL('../../docs/benchmarks.md', import.meta.url);
const drive = fileURLToPath(new URL('./drive.mjs', import.meta.url));
const inputs = new URL('./results/', import.meta.url);
const sizes = ['small', 'big'];
const runs = 5;
const metrics = [
  { row: 'startup to initialize response', unit: 'ms', fields: { startup: 'initMs' } },
  { row: 'open → diagnostics (schema cached)', unit: 'ms', fields: { 'warm open → diagnostics': 'warmOpenToDiagMs' } },
  { row: 'edit → diagnostics', unit: 'ms', fields: { 'edit → diagnostics': 'editToDiagAvgMs' } },
  { row: 'completion / hover', unit: 'ms', fields: { completion: 'completionMs', hover: 'hoverMs' } },
  { row: 'peak RSS', unit: 'MB', fields: { 'peak RSS': 'peakRssMB' } },
];
const notGated = ['parse only', '`oxyaml check`'];

function parseBudgets(plan) {
  const section = plan.split(/^## /m).find((section) => section.split('\n', 1)[0].trim() === 'Performance budgets');
  const table = section?.split(/\r?\n/).map((line) => line.trim()).filter((line) => line.startsWith('|')) ?? [];
  const [header, separator, ...rows] = table.map((line) => {
    const cells = line.split('|');
    if (cells.length !== 5 || cells.at(-1)) throw new Error(`invalid budget row: ${line}`);
    return cells.slice(1, -1).map((cell) => cell.trim());
  });
  if (header?.[0] !== 'Metric' || !/^small\b/.test(header[1]) || !/^big\b/.test(header[2])
    || !separator?.every((cell) => /^:?-{3,}:?$/.test(cell))) {
    throw new Error('expected a Metric / small / big table under Performance budgets');
  }
  const entries = new Map();
  for (const [label, small, big] of rows) {
    if (notGated.some((prefix) => label.startsWith(prefix))) continue;
    if (!metrics.some(({ row }) => row === label)) throw new Error(`unknown budget: ${label}`);
    if (entries.has(label)) throw new Error(`duplicate budget: ${label}`);
    entries.set(label, { small, big });
  }

  const budgets = {};
  for (const { row, unit } of metrics) {
    if (!entries.has(row)) throw new Error(`missing budget: ${row}`);
    budgets[row] = {};
    for (const size of sizes) {
      const cell = entries.get(row)[size];
      const match = new RegExp(`^≤\\s*(\\d+(?:\\.\\d+)?)\\s+${unit}$`).exec(cell);
      const value = Number(match?.[1]);
      if (!Number.isFinite(value)) throw new Error(`invalid budget for ${row} (${size}): ${cell}`);
      budgets[row][size] = value;
    }
  }
  return budgets;
}

function selfTest() {
  const plan = fs.readFileSync(defaultPlan, 'utf8');
  const editRow = /^\| edit → diagnostics \|.*$/m;
  const modified = plan.replace(editRow, '| edit → diagnostics | ≤ 0.25 ms | ≤ 1000 ms |');
  const budgets = parseBudgets(modified);
  assert.deepEqual(budgets['edit → diagnostics'], { small: 0.25, big: 1000 });
  assert.throws(() => parseBudgets(plan.replace(editRow, '')), /edit → diagnostics/);
  assert.throws(() => parseBudgets(plan.replace(editRow, '| edit → diagnostics | ≤ 1 MB | ≤ 60 ms |')),
    /edit → diagnostics.*small/);
  console.log('self-test: ok');
}

function measure(size, command) {
  const yaml = fileURLToPath(new URL(`${size}.yaml`, inputs));
  const schema = fileURLToPath(new URL('deployment.json', inputs));
  fs.accessSync(schema, fs.constants.R_OK);
  const result = spawnSync(process.execPath, [drive, '--runs', String(runs), yaml, schema, '--', ...command], {
    encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'],
  });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`drive.mjs failed for ${size} (${result.signal ?? `exit ${result.status}`})`);
  return JSON.parse(result.stdout);
}

function gate(budgets, command, jsonPath) {
  const results = Object.fromEntries(sizes.map((size) => [size, measure(size, command)]));
  if (jsonPath !== undefined) fs.writeFileSync(jsonPath, `${JSON.stringify({ results, budgets }, null, 2)}\n`);
  const misses = [];
  console.log(`| Metric (median of ${runs}) | small median / budget | big median / budget |`);
  console.log('|---|---:|---:|');
  for (const { row, unit, fields } of metrics) {
    for (const [label, key] of Object.entries(fields)) {
      const cells = sizes.map((size) => {
        const actual = results[size][key];
        const limit = budgets[row][size];
        const measured = Number.isFinite(actual) && (key !== 'peakRssMB' || actual > 0);
        const pass = measured && actual <= limit;
        const measurement = measured ? `${actual} ${unit}` : 'unavailable';
        if (!pass) misses.push(`${size} ${label} (${measurement}, budget ≤ ${limit} ${unit})`);
        return `${measurement} / ≤ ${limit} ${unit} (${pass ? 'PASS' : 'FAIL'})`;
      });
      console.log(`| ${label} | ${cells.join(' | ')} |`);
    }
  }
  console.log(`\n${notGated.join(' and ')}: not gated here`);
  for (const miss of misses) console.error(`FAIL ${miss}`);
  return misses.length ? 1 : 0;
}

function main(args) {
  if (args.length === 1 && args[0] === '--self-test') {
    selfTest();
    return 0;
  }

  const sep = args.indexOf('--');
  let options;
  try {
    if (sep === -1 || sep === args.length - 1) throw new Error('expected a server command after --');
    ({ values: options } = parseArgs({
      args: args.slice(0, sep),
      options: { budgets: { type: 'string' }, json: { type: 'string' } },
    }));
  } catch (error) {
    console.error(error.message);
    console.error('usage: node gate.mjs [--budgets <file.md>] [--json <report.json>] -- <server command> [args...]\n       node gate.mjs --self-test');
    return 2;
  }

  try {
    const budgets = parseBudgets(fs.readFileSync(options.budgets ?? defaultPlan, 'utf8'));
    return gate(budgets, args.slice(sep + 1), options.json);
  } catch (error) {
    console.error(`gate: ${error.message}`);
    return 1;
  }
}

process.exitCode = main(process.argv.slice(2));
