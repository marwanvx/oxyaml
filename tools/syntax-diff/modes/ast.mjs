// Mode `ast`: the converted AST of oxyaml_syntax (`Document::ast`) against `SingleYAMLDocument.root` of yaml-language-server's
// own parse() (the result of parser/ast-converter.js), built as yls's yamlDocumentsCache does: parse(text, options, textDocument).
// Per document one tree: id (first-visit order, so shared alias results are recognised), parent id, type, offset, length (bytes),
// internalNode (kind and start), customTagReturnType, value and children.
import { createRequire } from 'node:module';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { repoRoot } from '../lib.mjs';
import { value } from './doc.mjs';

export const name = 'ast';
export const example = 'dump';
export let args = ['ast'];

let parserOptions;
/** Sets yls's parser options (`yamlVersion`, `customTags`: the raw yaml.customTags strings) and the dump's arguments. */
export function configure({ version, customTags }) {
  parserOptions = { yamlVersion: version, customTags };
  args = ['ast', '--version', version, ...customTags.flatMap((t) => ['--custom-tag', t])];
}

const yaml = createRequire(import.meta.url)(path.join(repoRoot, 'tools/oracle/node_modules/yaml'));
const oracleDir = path.join(repoRoot, 'tools/oracle/node_modules');
const { parse } = await import(pathToFileURL(path.join(oracleDir, 'yaml-language-server/out/src/languageservice/parser/yamlParser07.js')).href);
const { TextDocument } = await import(pathToFileURL(path.join(oracleDir, 'vscode-languageserver-textdocument/lib/esm/main.js')).href);

/** map(i) = UTF-8 byte offset of UTF-16 index i. An index inside a surrogate pair maps to the start of the pair (a length
 * shortened by one unit drops the whole astral character in oxyaml); past the end it counts one byte per index. */
function utf8Map(text) {
  const map = new Uint32Array(text.length + 1);
  let b = 0;
  for (let i = 0; i < text.length; i++) {
    map[i] = b;
    const c = text.charCodeAt(i);
    if (c < 0x80) b += 1;
    else if (c < 0x800) b += 2;
    else if (c >= 0xd800 && c <= 0xdbff && i + 1 < text.length) {
      map[++i] = b;
      b += 4;
    } else b += 3;
  }
  map[text.length] = b;
  return (i) => (i <= text.length ? map[i] : map[text.length] + (i - text.length));
}

function internal(n, at) {
  const i = n.internalNode;
  if (yaml.isPair(i)) return ['pair', at(i.key.range[0])];
  const kind = yaml.isScalar(i) ? 'scalar' : yaml.isMap(i) ? 'map' : yaml.isSeq(i) ? 'seq' : yaml.isAlias(i) ? 'alias' : null;
  return kind && [kind, at(i.range[0])];
}

export function oracle(text) {
  const at = utf8Map(text);
  const doc = TextDocument.create('file:///a.yaml', 'yaml', 1, text);
  return parse(text, parserOptions, doc).documents.map((d) => {
    const ids = new Map();
    const dump = (n) => {
      if (!ids.has(n)) ids.set(n, ids.size);
      const o = {
        id: ids.get(n),
        parent: n.parent ? (ids.get(n.parent) ?? -1) : null,
        type: n.type,
        offset: at(n.offset),
        length: at(n.offset + n.length) - at(n.offset),
        src: internal(n, at),
      };
      if (typeof n.customTagReturnType === 'string') o.customTagReturnType = n.customTagReturnType;
      switch (n.type) {
        case 'object': o.properties = n.properties.map(dump); break;
        case 'array': o.items = n.items.map(dump); break;
        case 'property': o.key = n.keyNode ? dump(n.keyNode) : null; o.value = n.valueNode ? dump(n.valueNode) : null; break;
        case 'string': o.value = value(n.value); break;
        case 'number': o.value = value(n.value); o.isInteger = n.isInteger; break;
        case 'boolean': o.value = n.value; o.source = value(n.source); break;
        default: break;
      }
      return o;
    };
    return { root: d.root ? dump(d.root) : null };
  });
}
