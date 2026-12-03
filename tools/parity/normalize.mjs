// Normalization: one function per concern. normalize() applies them in order.
// Normalized results are what --record writes; the DIFFERENCES allow-list (differences.mjs)
// runs afterwards, on both sides, at comparison time.
import { pathToFileURL } from 'node:url';

export const SERVER_PLACEHOLDER = '<server>';

/** Recursively sort object keys so JSON output and comparison are order independent. */
export function sortKeys(v) {
  if (Array.isArray(v)) return v.map(sortKeys);
  if (v && typeof v === 'object') {
    return Object.fromEntries(Object.keys(v).sort().map((k) => [k, sortKeys(v[k])]));
  }
  return v;
}

// Arrays the LSP spec treats as sets (no meaning in the order). Only these are sorted:
//  - "diagnostics": by range (start, end) then message, then code;
//  - string lists keyed by SET_KEYS (trigger/commit characters, command ids).
// Everything else keeps server order because order is part of the result: completion items
// (sortText decides), document symbols, folding ranges, text edits, semantic token legends
// (index = token type id), capability arrays like documentSelector are never reordered.
const SET_KEYS = new Set(['triggerCharacters', 'retriggerCharacters', 'allCommitCharacters', 'commitCharacters', 'commands']);
const pos = (p) => [p?.line ?? 0, p?.character ?? 0];
const cmpArr = (a, b) => { for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return a[i] < b[i] ? -1 : 1; return 0; };
const str = (x) => (x === undefined ? '' : JSON.stringify(x));

export function sortSets(v, key = '') {
  if (Array.isArray(v)) {
    const items = v.map((x) => sortSets(x));
    if (key === 'diagnostics') {
      return items.sort((a, b) =>
        cmpArr([...pos(a.range?.start), ...pos(a.range?.end)], [...pos(b.range?.start), ...pos(b.range?.end)]) ||
        (a.message ?? '').localeCompare(b.message ?? '') ||
        str(a.code).localeCompare(str(b.code)));
    }
    if (SET_KEYS.has(key) && items.every((x) => typeof x === 'string')) return items.sort();
    return items;
  }
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, sortSets(x, k)]));
  return v;
}

/** Replace the corpus root (and the repo root) inside any string with stable prefixes. */
export function relativizeUris(v, { corpusRoot, repoRoot }) {
  const reps = [];
  if (corpusRoot) reps.push([pathToFileURL(corpusRoot).href, 'file://<corpus>'], [corpusRoot, '<corpus>']);
  if (repoRoot) reps.push([pathToFileURL(repoRoot).href, 'file://<repo>'], [repoRoot, '<repo>']);
  const rep = (s) => reps.reduce((acc, [a, b]) => acc.split(a).join(b), s);
  const walk = (x) => {
    if (typeof x === 'string') return rep(x);
    if (Array.isArray(x)) return x.map(walk);
    if (x && typeof x === 'object') return Object.fromEntries(Object.entries(x).map(([k, y]) => [rep(k), walk(y)]));
    return x;
  };
  return walk(v);
}

/** Replace the server's own name in diagnostic "source" strings with a placeholder. */
export function maskServerName(v, names = ['yaml-language-server', 'oxyaml']) {
  const walk = (x, key) => {
    if (typeof x === 'string') return key === 'source' ? names.reduce((s, n) => s.split(n).join(SERVER_PLACEHOLDER), x) : x;
    if (Array.isArray(x)) return x.map((y) => walk(y));
    if (x && typeof x === 'object') return Object.fromEntries(Object.entries(x).map(([k, y]) => [k, walk(y, k)]));
    return x;
  };
  return walk(v);
}

// serverInfo is NOT masked here: DIFFERENCES.md entry 3 owns it (differences.mjs).
export function normalize(v, ctx) {
  return sortKeys(maskServerName(relativizeUris(sortSets(v), ctx)));
}
