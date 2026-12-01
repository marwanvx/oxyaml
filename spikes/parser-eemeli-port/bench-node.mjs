// Usage: node bench-node.mjs FILE [N=10]  -> median ms of N runs for eemeli's Lexer and Lexer+Parser (full CST)
import { createRequire } from 'node:module';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
const here = path.dirname(fileURLToPath(import.meta.url));
const require = createRequire(import.meta.url);
const { Parser, Lexer } = require(path.resolve(here, '../../tools/oracle/node_modules/yaml'));
const file = process.argv[2];
const n = Number(process.argv[3] ?? 10);
const mode = process.argv[4]; // 'once' -> single parse (for RSS)
const text = readFileSync(file, 'utf8');
if (mode === 'once') { let c = 0; for (const t of new Parser().parse(text)) c++; console.log(c + ' top-level tokens'); process.exit(0); }
const med = a => a.slice().sort((x, y) => x - y)[a.length >> 1];
const lex = [], full = [];
for (let i = 0; i < n; i++) {
  let t = performance.now(); let c = 0;
  for (const _ of new Lexer().lex(text)) c++;
  lex.push(performance.now() - t);
  t = performance.now();
  let k = 0; for (const _ of new Parser().parse(text)) k++;
  full.push(performance.now() - t);
}
console.log(JSON.stringify({ file, runs: n, lexer_ms_median: +med(lex).toFixed(3), lexer_parser_ms_median: +med(full).toFixed(3), first_run_lexer_parser_ms: +full[0].toFixed(3) }));
