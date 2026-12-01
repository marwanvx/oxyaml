// Small structural JSON diff. Returns [{ path, kind: 'changed'|'missing'|'extra', oracle, candidate }].
// "missing" = present in the oracle result only, "extra" = present in the candidate only.
const isObj = (x) => x && typeof x === 'object' && !Array.isArray(x);

export function diff(a, b, path = '$', out = []) {
  if (Array.isArray(a) && Array.isArray(b)) {
    const n = Math.max(a.length, b.length);
    for (let i = 0; i < n; i++) {
      const p = path + '[' + i + ']';
      if (i >= a.length) out.push({ path: p, kind: 'extra', candidate: b[i] });
      else if (i >= b.length) out.push({ path: p, kind: 'missing', oracle: a[i] });
      else diff(a[i], b[i], p, out);
    }
  } else if (isObj(a) && isObj(b)) {
    for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
      const p = path + '.' + k;
      if (!(k in b)) out.push({ path: p, kind: 'missing', oracle: a[k] });
      else if (!(k in a)) out.push({ path: p, kind: 'extra', candidate: b[k] });
      else diff(a[k], b[k], p, out);
    }
  } else if (JSON.stringify(a) !== JSON.stringify(b)) {
    out.push({ path, kind: 'changed', oracle: a, candidate: b });
  }
  return out;
}

const show = (v) => { const s = JSON.stringify(v); return s === undefined ? 'undefined' : s.length > 300 ? s.slice(0, 300) + '...' : s; };
export const formatDiff = (d) =>
  d.map((e) => (e.kind === 'changed' ? '~ ' + e.path + '\n    oracle:    ' + show(e.oracle) + '\n    candidate: ' + show(e.candidate)
    : e.kind === 'missing' ? '- ' + e.path + ' (candidate lacks) ' + show(e.oracle) : '+ ' + e.path + ' (candidate adds) ' + show(e.candidate))).join('\n');
