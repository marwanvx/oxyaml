// Prints eemeli/yaml's CST (new Parser().parse(text)) as one JSON array per line per file,
// with every "offset" converted from UTF-16 code units to UTF-8 byte offsets.
// Usage: node cst-dump.mjs FILE...      (module: import { dumpCst } from './cst-dump.mjs')
import { createRequire } from 'node:module';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const here = path.dirname(fileURLToPath(import.meta.url));
const require = createRequire(import.meta.url);
const { Parser } = require(path.resolve(here, '../../tools/oracle/node_modules/yaml'));

/** map[i] = UTF-8 byte offset of UTF-16 index i (i in 0..=len) */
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
      map[++i] = b; // index of the low surrogate (never an offset in practice)
    } else b += 3;
  }
  map[text.length] = b;
  return map;
}

function convert(v, map) {
  if (Array.isArray(v)) return v.map(x => convert(x, map));
  if (v && typeof v === 'object') {
    const o = {};
    for (const k of Object.keys(v)) o[k] = k === 'offset' ? map[v[k]] : convert(v[k], map);
    return o;
  }
  return v;
}

export function readText(file) {
  // same decoding as the Rust side: UTF-8, invalid sequences -> U+FFFD, BOM kept
  return readFileSync(file).toString('utf8');
}

export function dumpCst(text) {
  const map = utf8Map(text);
  return convert([...new Parser().parse(text)], map);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  for (const f of process.argv.slice(2)) {
    let out;
    try {
      out = JSON.stringify(dumpCst(readText(f)));
    } catch (e) {
      out = 'null';
    }
    process.stdout.write(out + '\n');
  }
}
