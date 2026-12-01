// Differential fuzz input generator: mutates corpus files with a seeded PRNG (the M0 spike's mutator).
import fs from 'node:fs';
import path from 'node:path';
import { corpusRoot } from '../corpus/sets.mjs';

const FRAGS = ['- ', '? ', ': ', ':', '-', '{', '}', '[', ']', ',', '"', "'", '|', '>', '|2', '>-', '|+', '&a ', '*a', '!t ', '!!str ', '%YAML 1.2\n', '---', '...', '#', ' #c', '\t', '  ', '\n', '\r\n', '\r', 'é', '\u{1F600}', '\uFEFF', '\\', '\\"', "''", '? a\n: b\n', '[a, b]', '{a: 1}'];

export function makeFuzzer(relFiles, seed) {
  // Small files only: a mutation of a 1 MB file costs as much as it finds.
  const pool = relFiles.filter((f) => fs.statSync(path.join(corpusRoot, f)).size < 6000);
  if (!pool.length) throw new Error('no corpus files under 6000 bytes in this set to mutate');
  let state = seed;
  const rnd = () => ((state = (state * 1664525 + 1013904223) >>> 0) / 2 ** 32);
  const ri = (n) => Math.floor(rnd() * n);
  function mutate(s) {
    const k = 1 + ri(4);
    for (let i = 0; i < k; i++) {
      const m = ri(8);
      const lines = s.split('\n');
      if (m === 0) lines.splice(ri(lines.length), 1);
      else if (m === 1) { const j = ri(lines.length); lines.splice(j, 0, lines[j]); }
      else if (m === 2) { const j = ri(lines.length); lines[j] = ' '.repeat(ri(5)) + lines[j].trimStart(); }
      else if (m === 3) { const j = ri(lines.length); lines[j] = '\t' + lines[j]; }
      else if (m === 4) { s = lines.join('\n'); s = s.slice(0, ri(s.length + 1)); continue; }
      else { s = lines.join('\n'); const p = ri(s.length + 1); s = s.slice(0, p) + FRAGS[ri(FRAGS.length)] + s.slice(p); continue; }
      s = lines.join('\n');
    }
    return s;
  }
  return () => mutate(fs.readFileSync(path.join(corpusRoot, pool[ri(pool.length)]), 'utf8'));
}
