// Mode `doc`: oxyaml_syntax::parse (composer) against yaml-language-server's own parse() (parser/yamlParser07.js),
// so the options are exactly yls's: { strict: false, version: '1.2', keepSourceTokens: true, customTags: [!include] }.
// Per document: errors and warnings (code, message, pos), directives, ranges, comments and the composed node tree.
import { createRequire } from 'node:module';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { repoRoot } from '../lib.mjs';

export const name = 'doc';
export const example = 'dump';
export let args = ['doc'];

let parserOptions;
/** Sets yls's parser options (`yamlVersion`, `customTags`: the raw yaml.customTags strings) and the dump's arguments. */
export function configure({ version, customTags }) {
  parserOptions = { yamlVersion: version, customTags };
  args = ['doc', '--version', version, ...customTags.flatMap((t) => ['--custom-tag', t])];
}

const require = createRequire(import.meta.url);
const yaml = require(path.join(repoRoot, 'tools/oracle/node_modules/yaml'));
const { parse } = await import(pathToFileURL(path.join(repoRoot, 'tools/oracle/node_modules/yaml-language-server/out/src/languageservice/parser/yamlParser07.js')).href);

/** map(i) = UTF-8 byte offset of UTF-16 index i; past the end it keeps counting one byte per index (eemeli's [n, n + 1] ranges). */
export function utf8Map(text) {
  const map = new Uint32Array(text.length + 1);
  let b = 0;
  for (let i = 0; i < text.length; i++) {
    map[i] = b;
    const c = text.charCodeAt(i);
    if (c < 0x80) b += 1;
    else if (c < 0x800) b += 2;
    else if (c >= 0xd800 && c <= 0xdbff && i + 1 < text.length) {
      b += 4;
      map[++i] = b; // an index inside a pair maps to the end of the pair
    } else b += 3;
  }
  map[text.length] = b;
  return (i) => (i <= text.length ? map[i] : map[text.length] + (i - text.length));
}

// Rust strings cannot hold an unpaired surrogate; messages carry U+FFFD for it (see the doc comment of JsString).
const LONE = /[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/g;
const msg = (m) => m.replace(LONE, '�');

function num(v) {
  if (Number.isNaN(v)) return 'NaN';
  const f = new Float64Array([v]);
  return new BigUint64Array(f.buffer)[0].toString(16).padStart(16, '0');
}

export function value(v) {
  if (v === null) return { t: 'null' };
  if (v === undefined) return { t: 'undef' };
  switch (typeof v) {
    case 'boolean': return { t: 'bool', v };
    case 'number': return { t: 'num', v: num(v) };
    case 'string': return { t: 'str', v };
    case 'symbol': return { t: 'sym' };
    default:
      if (v instanceof Date) return { t: 'date', v: num(v.getTime()) };
      if (v instanceof Uint8Array) return { t: 'bin', v: Buffer.from(v).toString('hex') };
      return { t: 'other', v: Object.prototype.toString.call(v) };
  }
}

function node(n, at) {
  const o = { range: n.range.map(at), spaceBefore: !!n.spaceBefore };
  if (n.tag !== undefined && n.tag !== null) o.tag = msg(n.tag);
  if (n.anchor !== undefined) o.anchor = n.anchor;
  if (n.comment !== undefined && n.comment !== null) o.comment = n.comment;
  if (n.commentBefore !== undefined && n.commentBefore !== null) o.commentBefore = n.commentBefore;
  // yls's getCustomTagReturnType: only a string counts (a tag like `scalar:constructor` stores a function)
  if (typeof n.customTagReturnType === 'string') o.customTagReturnType = n.customTagReturnType;
  if (yaml.isScalar(n)) {
    o.kind = 'scalar';
    if (n.type) o.type = n.type;
    o.value = value(n.value);
  } else if (yaml.isMap(n)) {
    o.kind = 'map';
    o.flow = !!n.flow;
    o.items = n.items.map((p) => ({ key: node(p.key, at), value: p.value ? node(p.value, at) : null }));
  } else if (yaml.isSeq(n)) {
    o.kind = 'seq';
    o.flow = !!n.flow;
    // !!omap and !!pairs: resolvePairs turned the items into pairs
    o.items = n.items.map((i) => (yaml.isPair(i) ? { kind: 'pair', key: node(i.key, at), value: i.value ? node(i.value, at) : null } : node(i, at)));
  } else if (yaml.isAlias(n)) {
    o.kind = 'alias';
    o.source = n.source;
  } else {
    o.kind = 'unknown:' + Object.prototype.toString.call(n);
  }
  return o;
}

export function oracle(text) {
  const at = utf8Map(text);
  const err = (e) => ({ code: e.code, message: msg(e.message), pos: e.pos.map(at) });
  return parse(text, parserOptions).documents.map(({ internalDocument: d }) => {
    const o = {
      errors: d.errors.map(err),
      warnings: d.warnings.map(err),
      version: d.directives.yaml.version,
      explicit: !!d.directives.yaml.explicit,
      tags: { ...d.directives.tags },
      docStart: !!d.directives.docStart,
      docEnd: !!d.directives.docEnd,
      range: d.range.map(at),
      contents: d.contents ? node(d.contents, at) : null,
    };
    if (d.comment) o.comment = d.comment;
    if (d.commentBefore) o.commentBefore = d.commentBefore;
    return o;
  });
}
