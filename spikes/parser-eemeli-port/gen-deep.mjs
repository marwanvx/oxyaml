// Usage: node gen-deep.mjs KIND N OUT   (KIND: seq | map | flow | seqdedent | mapdedent)
import { writeFileSync } from 'node:fs';
const [kind, n, out] = [process.argv[2], Number(process.argv[3]), process.argv[4]];
let s = '';
if (kind === 'seq') s = '- '.repeat(n) + 'x\n';
else if (kind === 'flow') s = '['.repeat(n) + 'x' + ']'.repeat(n) + '\n';
else if (kind === 'map') { for (let i = 0; i < n; i++) s += ' '.repeat(i) + 'k:\n'; s += ' '.repeat(n) + 'x\n'; }
else if (kind === 'seqdedent') { for (let i = 0; i < n; i++) s += ' '.repeat(i) + '-\n'; s += 'x: 1\n'; }
else if (kind === 'mapdedent') { for (let i = 0; i < n; i++) s += ' '.repeat(i) + 'k:\n'; s += 'x: 1\n'; }
writeFileSync(out, s);
