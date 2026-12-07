// Deterministic position sampling for completion, hover, definition, rename and on-type parity categories.
import crypto from 'node:crypto';
import { mulberry32 } from './categories/selection.mjs';

const CAP = 20;

const cmpPos = (a, b) => a.line - b.line || a.character - b.character;

function rngFor(rel) {
  return mulberry32(crypto.createHash('sha256').update(rel).digest().readUInt32LE(0));
}

function dedupe(positions) {
  const seen = new Set();
  const out = [];
  for (const p of positions) {
    const k = p.line + ':' + p.character;
    if (!seen.has(k)) { seen.add(k); out.push(p); }
  }
  return out;
}

function samplePool(pool, cap, rnd) {
  if (pool.length <= cap) return [...pool];
  const copy = [...pool];
  for (let i = 0; i < cap; i++) {
    const j = i + Math.floor(rnd() * (copy.length - i));
    [copy[i], copy[j]] = [copy[j], copy[i]];
  }
  return copy.slice(0, cap);
}

// Match an unquoted mapping key: optional indentation/sequence dashes, key, colon, then spaces or EOL.
const KV_RE = /^(\s*(?:-\s+)*)((?:"(?:\\.|[^"\\])*"|'(?:''|[^'])*'|[^#\s{}\[\],][^:#{}\[\]]*?))\s*:([ \t]+|$)/;
const DASH_RE = /^(\s*(?:-\s+)+)/;
const BLOCK_SCALAR_RE = /(?:^|:\s*|-\s+)[|>][+-]?\d*\s*(?:#.*)?$/;

function scanAnchorsAndAliasesOnLine(line, lineIndex) {
  const found = [];
  let inSingle = false;
  let inDouble = false;
  for (let j = 0; j < line.length; j++) {
    const ch = line[j];
    if (inSingle) {
      if (ch === "'") {
        if (line[j + 1] === "'") j++;
        else inSingle = false;
      }
    } else if (inDouble) {
      if (ch === '\\') j++;
      else if (ch === '"') inDouble = false;
    } else {
      const prev = j === 0 ? '' : line[j - 1];
      const atBoundary = j === 0 || /[\s\[{,:?-]/.test(prev);
      if (ch === "'" && atBoundary) { inSingle = true; continue; }
      if (ch === '"' && atBoundary) { inDouble = true; continue; }
      if (ch === '#' && (j === 0 || /\s/.test(prev))) break;
      if ((ch === '&' || ch === '*') && atBoundary) {
        const m = /^([^\s\[\]{},]+)/.exec(line.slice(j + 1));
        if (m) {
          // Skip shell `&&` and markdown `**` bare pairs; YAML anchors/aliases have a name.
          if (!(m[1] === ch && (j + 2 >= line.length || /\s/.test(line[j + 2])))) {
            found.push({ kind: ch === '*' ? 'alias' : 'anchor', line: lineIndex, character: j + 1 });
          }
          j += m[0].length;
        }
      }
    }
  }
  return found;
}

function scanDocument(text) {
  const lines = text.split(/\r\n|\r|\n/);
  const n = lines.length;
  const prevIndent = new Array(n).fill(0);
  const nextIndent = new Array(n).fill(0);
  let cur = 0;
  for (let i = 0; i < n; i++) {
    prevIndent[i] = cur;
    if (lines[i].trim().length > 0) cur = lines[i].match(/^[ \t]*/)[0].length;
  }
  cur = 0;
  for (let i = n - 1; i >= 0; i--) {
    nextIndent[i] = cur;
    if (lines[i].trim().length > 0) cur = lines[i].match(/^[ \t]*/)[0].length;
  }

  const keys = [];
  const values = [];
  const dashes = [];
  const empties = [];
  const anchors = [];
  const aliases = [];

  let inBlock = false;
  let blockBaseIndent = 0;

  for (let i = 0; i < n; i++) {
    const l = lines[i];
    if (l.trim().length === 0) {
      empties.push({ line: i, character: prevIndent[i] }, { line: i, character: nextIndent[i] });
      continue;
    }
    const indent = l.match(/^[ \t]*/)[0].length;
    if (inBlock) {
      if (indent > blockBaseIndent) continue;
      inBlock = false;
    }
    if (/^\s*#/.test(l)) continue;

    const dash = DASH_RE.exec(l);
    if (dash) dashes.push({ line: i, character: dash[1].length });

    const kv = KV_RE.exec(l);
    if (kv) {
      keys.push({ line: i, character: kv[1].length });
      if (kv[3].length > 0) values.push({ line: i, character: kv[0].length });
    }

    for (const hit of scanAnchorsAndAliasesOnLine(l, i)) {
      const pos = { line: hit.line, character: hit.character };
      if (hit.kind === 'alias') aliases.push(pos);
      else anchors.push(pos);
    }

    if (BLOCK_SCALAR_RE.test(l)) {
      inBlock = true;
      blockBaseIndent = indent;
    }
  }

  const last = n - 1;
  const eof = { line: last, character: lines[last].length };
  return { keys, values, dashes, empties, anchors, aliases, eof };
}

/** Completion positions: key starts, value starts, after "- ", empty/ws lines at prev/next indent, plus EOF (cap 20). */
export function completionPositions(rel, text) {
  const { keys, values, dashes, empties, eof } = scanDocument(text);
  const eofKey = eof.line + ':' + eof.character;
  const pool = dedupe([...keys, ...values, ...dashes, ...empties]).filter((p) => p.line + ':' + p.character !== eofKey);
  const picked = samplePool(pool, CAP - 1, rngFor(rel));
  picked.push(eof);
  return picked.sort(cmpPos);
}

/** Hover positions: key starts, value starts (including sequence items), and every alias *name (cap 20). */
export function hoverPositions(rel, text) {
  const { keys, values, dashes, aliases } = scanDocument(text);
  const rnd = rngFor(rel);
  const aliasPicked = samplePool(dedupe(aliases), CAP, rnd);
  const aliasSet = new Set(aliasPicked.map((p) => p.line + ':' + p.character));
  const rest = dedupe([...keys, ...values, ...dashes]).filter((p) => !aliasSet.has(p.line + ':' + p.character));
  const restPicked = samplePool(rest, CAP - aliasPicked.length, rnd);
  return [...aliasPicked, ...restPicked].sort(cmpPos);
}

/** Anchor and alias name positions for definition and rename (cap 20). */
export function anchorPositions(rel, text) {
  const { anchors, aliases } = scanDocument(text);
  const pool = dedupe([...anchors, ...aliases]);
  return samplePool(pool, CAP, rngFor(rel)).sort(cmpPos);
}

/** Starts of lines following a newline-formatting trigger (cap 20). */
export function onTypePositions(rel, text) {
  const lines = text.split(/\r\n|\r|\n/);
  const pool = [];
  for (let line = 1; line < lines.length; line++) {
    const previous = lines[line - 1];
    if (/[:|]$/.test(previous.trimEnd()) || previous.includes(' - ')) pool.push({ line, character: 0 });
  }
  return samplePool(pool, CAP, rngFor(rel)).sort(cmpPos);
}
