// usage: node ref.mjs <listfile>   (listfile: one path per line). Prints {file, errors:[{code,line,col}]} per file.
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
const require = createRequire('/home/marwan/oxyaml/tools/oracle/');
const { parseAllDocuments, LineCounter } = require('yaml');
if (process.argv[2] === '--bench') {
  const text = readFileSync(process.argv[3], 'utf8'); const n = +process.argv[4]; const ts = [];
  for (let i = 0; i < n; i++) { const t = performance.now(); parseAllDocuments(text); ts.push(performance.now() - t); }
  ts.sort((a, b) => a - b); console.log(ts[Math.floor(n / 2)].toFixed(3)); process.exit(0);
}
const files = readFileSync(process.argv[2], 'utf8').split('\n').filter(Boolean);
for (const file of files) {
  let text; try { text = readFileSync(file, 'utf8'); } catch { continue; }
  const lc = new LineCounter();
  let errors = [];
  try {
    const docs = parseAllDocuments(text, { lineCounter: lc, prettyErrors: false });
    for (const d of Array.isArray(docs) ? docs : [docs]) for (const e of d.errors) {
      const p = lc.linePos(e.pos[0]);
      errors.push({ code: e.code, line: p.line, col: p.col });
    }
  } catch (e) { errors.push({ code: 'THROW', line: 0, col: 0 }); }
  console.log(JSON.stringify({ file, errors }));
}
