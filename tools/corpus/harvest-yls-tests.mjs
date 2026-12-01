// Harvest YAML inputs from yls's own tests. Pinned: redhat-developer/yaml-language-server tag 2.0.0,
// commit 6301340c3dd5386a801605bde244486cc24581e0 (same as manifest.txt "yls-fixtures").
// Usage: node tools/corpus/harvest-yls-tests.mjs <path to yls checkout at that commit>
// Writes tools/corpus/yls-tests/<test-file>-<n>.yaml (exact bytes), deduped by content across all files.
// Extracts string and template literals (no ${} interpolation) from test/*.test.ts that look like YAML
// documents: a literal passed to a YAML helper call, or any literal containing a newline.
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(process.argv[2] ?? '');
const out = path.join(path.dirname(fileURLToPath(import.meta.url)), 'yls-tests');
const sha = execFileSync('git', ['-C', root, 'rev-parse', 'HEAD']).toString().trim();
if (sha !== '6301340c3dd5386a801605bde244486cc24581e0') throw new Error('wrong yls commit ' + sha);

const HELPERS = /(setupTextDocument|setupSchemaIDTextDocument|parseSetup|toContent|parse|parseYAML|validate|doValidation|getFoldingRanges|getSelectionRanges|findDocumentSymbols2?|getDocumentSymbols|TextDocument\.create|createTextDocument)\s*\(\s*(?:[^()]*,\s*)?$/;

/** Unescape a JS string/template body; returns null on an unknown escape. */
function unescape(s, tpl) {
  let r = '';
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (c !== '\\') { r += c; continue; }
    const n = s[++i];
    const simple = { n: '\n', r: '\r', t: '\t', b: '\b', f: '\f', v: '\v', 0: '\0', "'": "'", '"': '"', '\\': '\\', '`': '`', $: '$' };
    if (n === '\n') continue;
    if (n === 'x') { r += String.fromCharCode(parseInt(s.substr(i + 1, 2), 16)); i += 2; }
    else if (n === 'u') {
      if (s[i + 1] === '{') { const e = s.indexOf('}', i); r += String.fromCodePoint(parseInt(s.slice(i + 2, e), 16)); i = e; }
      else { r += String.fromCharCode(parseInt(s.substr(i + 1, 4), 16)); i += 4; }
    } else if (n in simple) r += simple[n];
    else r += n;
  }
  return tpl ? r.replace(/\r\n?/g, '\n') : r;
}

/** All literals of a TS source: { text, before } (before = source text preceding it, for helper detection). */
function literals(src) {
  const res = [];
  let i = 0;
  while (i < src.length) {
    const c = src[i], d = src[i + 1];
    if (c === '/' && d === '/') { while (i < src.length && src[i] !== '\n') i++; continue; }
    if (c === '/' && d === '*') { i = src.indexOf('*/', i + 2) + 2; continue; }
    if (c === "'" || c === '"') {
      let j = i + 1;
      while (src[j] !== c) { if (src[j] === '\\') j++; j++; }
      res.push({ text: unescape(src.slice(i + 1, j)), before: src.slice(Math.max(0, i - 160), i) });
      i = j + 1; continue;
    }
    if (c === '`') {
      let j = i + 1, interp = false;
      while (src[j] !== '`') {
        if (src[j] === '\\') j++;
        else if (src[j] === '$' && src[j + 1] === '{') { interp = true; let depth = 0; do { if (src[j] === '{') depth++; else if (src[j] === '}') depth--; j++; } while (depth); continue; }
        j++;
      }
      if (!interp) res.push({ text: unescape(src.slice(i + 1, j), true), before: src.slice(Math.max(0, i - 160), i) });
      else res.push({ skipped: true });
      i = j + 1; continue;
    }
    i++;
  }
  return res;
}

const files = fs.readdirSync(path.join(root, 'test')).filter((f) => f.endsWith('.test.ts')).sort();
fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(out, { recursive: true });
const seen = new Set();
let kept = 0, skippedInterp = 0, dup = 0, rejected = 0;
for (const f of files) {
  let n = 0;
  for (const l of literals(fs.readFileSync(path.join(root, 'test', f), 'utf8'))) {
    if (l.skipped) { skippedInterp++; continue; }
    const t = l.text;
    const viaHelper = HELPERS.test(l.before.slice(l.before.search(/[^\n]*$/)));
    if (!(t.includes('\n') || viaHelper) || t.length === 0 || t.length > 100000) { rejected++; continue; }
    if (/^[\w./:@#-]*$/.test(t) && !t.includes(':')) { rejected++; continue; } // bare words, paths, ids
    if (t.includes('yaml-bomb')) { rejected++; continue; } // exponential alias expansion: yls hangs on documentSymbol/selectionRange
    if (/\$schema["']?\s*(=|:)\s*["']?https?:/.test(t)) { rejected++; continue; } // modeline or in-document $schema with an http(s) URL: network fetch, not reproducible offline
    if (seen.has(t)) { dup++; continue; }
    seen.add(t);
    fs.writeFileSync(path.join(out, `${f.replace(/\.test\.ts$/, '')}-${++n}.yaml`), t);
    kept++;
  }
}
console.log(JSON.stringify({ sha, files: files.length, kept, skippedInterp, dup, rejected }));
