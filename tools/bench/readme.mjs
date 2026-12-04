// Measures oxyaml and yaml-language-server on the same machine and writes docs/assets/benchmarks.json
// (the README chart data; render it with chart.mjs). Usage: node tools/bench/readme.mjs [oxyaml binary]
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';

const root = new URL('../../', import.meta.url);
const path = (p) => new URL(p, root).pathname;
const oxyaml = process.argv[2] ?? path('target/release/oxyaml');
const yls = ['node', path('tools/oracle/node_modules/yaml-language-server/bin/yaml-language-server')];
const ylsVersion = JSON.parse(fs.readFileSync(path('tools/oracle/node_modules/yaml-language-server/package.json'), 'utf8')).version;

function measure(size, server) {
  const run = spawnSync('node', [path('tools/bench/drive.mjs'), '--runs', '5', path(`tools/bench/results/${size}.yaml`),
    path('tools/bench/results/deployment.json'), '--', ...server, '--stdio'], { encoding: 'utf8', maxBuffer: 1 << 26 });
  if (run.status !== 0) throw new Error(`drive.mjs failed for ${server[0]} on ${size}: ${run.stderr}`);
  const { stats } = JSON.parse(run.stdout.trim().split('\n').pop());
  const m = (k) => stats[k].median;
  return { open: m('warmOpenToDiagMs'), edit: m('editToDiagAvgMs'), rss: m('peakRssMB'), completion: m('completionMs'), hover: m('hoverMs'), startup: m('initMs') };
}

const cpus = os.cpus();
const data = {
  measured: new Date().toISOString().slice(0, 10),
  machine: `${process.env.GITHUB_ACTIONS ? 'GitHub Actions ubuntu-latest, ' : ''}${os.platform()} ${os.arch()}, ${cpus[0].model.trim()} (${cpus.length} threads), Node.js ${process.versions.node}, yaml-language-server ${ylsVersion}`,
  method: 'node tools/bench/drive.mjs --runs 5 (median), warm open (schema compiled), mean of 10 edits',
};
for (const [size, lines, documents] of [['small', 500, 20], ['big', 50000, 2000]]) {
  data[size] = { lines, documents, oxyaml: measure(size, [oxyaml]), yls: measure(size, yls) };
}
fs.writeFileSync(path('docs/assets/benchmarks.json'), JSON.stringify(data, null, 2) + '\n');
console.log(JSON.stringify(data, null, 2));
