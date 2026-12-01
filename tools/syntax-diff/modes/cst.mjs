// Mode `cst`: oxyaml_syntax::cst against eemeli/yaml's `new Parser().parse(text)`.
// A mode exports { name, example, args, oracle(text) }:
//   example : the cargo example of oxyaml_syntax that prints one JSON line per file
//   args    : its leading arguments (the mode name for the example)
//   oracle  : the same JSON value computed by the oracle from the file text (throws if the oracle throws)
import { createRequire } from 'node:module';
import path from 'node:path';
import { repoRoot } from '../lib.mjs';

export const name = 'cst';
export const example = 'dump';
export const args = ['cst'];

const require = createRequire(import.meta.url);
const { Parser } = require(path.join(repoRoot, 'tools/oracle/node_modules/yaml'));

/** map[i] = UTF-8 byte offset of UTF-16 index i (i in 0..=len). */
function utf8Map(text) {
  const map = new Uint32Array(text.length + 1);
  let b = 0;
  for (let i = 0; i < text.length; i++) {
    map[i] = b;
    const c = text.charCodeAt(i);
    if (c < 0x80) b += 1;
    else if (c < 0x800) b += 2;
    else if (c >= 0xd800 && c <= 0xdbff && i + 1 < text.length) {
      b += 4; // surrogate pair: 4 bytes in total
      map[++i] = b; // the low surrogate is never an offset in practice
    } else b += 3;
  }
  map[text.length] = b;
  return map;
}

// eemeli's offsets are UTF-16 code units; oxyaml's are UTF-8 bytes. Convert before comparing.
function convert(v, map) {
  if (Array.isArray(v)) return v.map((x) => convert(x, map));
  if (v && typeof v === 'object') {
    const o = {};
    for (const k of Object.keys(v)) o[k] = k === 'offset' ? map[v[k]] : convert(v[k], map);
    return o;
  }
  return v;
}

export function oracle(text) {
  return convert([...new Parser().parse(text)], utf8Map(text));
}
