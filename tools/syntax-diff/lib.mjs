// Shared helpers for the syntax-diff modes.
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');

/** Key-order independent JSON text, so two structurally equal values compare equal as strings. */
export function canon(v) {
  if (Array.isArray(v)) return '[' + v.map(canon).join(',') + ']';
  if (v && typeof v === 'object') {
    return '{' + Object.keys(v).sort().map((k) => JSON.stringify(k) + ':' + canon(v[k])).join(',') + '}';
  }
  return JSON.stringify(v);
}

/** Path and values of the first difference between two JSON values (a = oracle, b = oxyaml), or null. */
export function firstDiff(a, b, p = '$') {
  const show = (v) => JSON.stringify(v)?.slice(0, 80);
  if (typeof a !== typeof b || Array.isArray(a) !== Array.isArray(b) || (a === null) !== (b === null)) {
    return p + ' oracle=' + show(a) + ' oxyaml=' + show(b);
  }
  if (a && typeof a === 'object') {
    for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
      if (!(k in a)) return p + '.' + k + ' only in oxyaml';
      if (!(k in b)) return p + '.' + k + ' only in oracle';
      const d = firstDiff(a[k], b[k], p + (Array.isArray(a) ? '[' + k + ']' : '.' + k));
      if (d) return d;
    }
    return null;
  }
  return a === b ? null : p + ' oracle=' + show(a) + ' oxyaml=' + show(b);
}
