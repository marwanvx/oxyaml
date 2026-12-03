// Category "selection": textDocument/selectionRange per file, one request with up to SAMPLES+3 positions:
//   the start (0:0) and the end of the file, one position far past the end of the last line, and up to SAMPLES positions on
//   non-empty lines chosen by a PRNG seeded with the file's path (same positions for every server and every run).
//   When the file has astral characters (UTF-16 surrogate pairs), the position between the two units of the first one is added.
// The answer is a list parallel to the positions (order is part of the result, nothing is sorted). Positions are recorded with it.
import crypto from 'node:crypto';
import { compact, outcome, withDocument } from '../structure.mjs';

const SAMPLES = 20;

export function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export function samplePositions(rel, text) {
  const lines = text.split(/\r\n|\r|\n/); // vscode TextDocument line breaks
  const rnd = mulberry32(crypto.createHash('sha256').update(rel).digest().readUInt32LE(0));
  const last = lines.length - 1;
  const out = [{ line: 0, character: 0 }, { line: last, character: lines[last].length }, { line: last, character: lines[last].length + 5 }];
  const filled = lines.map((l, i) => [l, i]).filter(([l]) => l.trim().length);
  for (let k = 0; k < SAMPLES && filled.length; k++) {
    const [l, i] = filled[Math.floor(rnd() * filled.length)];
    out.push({ line: i, character: Math.floor(rnd() * (l.length + 1)) });
  }
  for (const [l, i] of lines.map((l, i) => [l, i])) {
    const m = /[\ud800-\udbff][\udc00-\udfff]/.exec(l);
    if (m) { out.push({ line: i, character: m.index + 1 }); break; }
  }
  return out;
}

export default {
  name: 'selection',
  perFile: true,
  concurrency: 16,
  async run(ctx, input) {
    const positions = samplePositions(input.rel, input.text);
    const res = await withDocument(ctx.client, input, (c) => c.request('textDocument/selectionRange', { textDocument: { uri: input.uri }, positions }));
    return { positions, ranges: compact(ctx, outcome(res)) };
  },
};
