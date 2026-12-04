import { readFileSync, writeFileSync } from 'node:fs';
import { Script } from 'node:vm';

const bundle = readFileSync(new URL('../oracle/node_modules/prettier/doc.js', import.meta.url), 'utf8');
const read = (pattern) => {
  const match = bundle.match(pattern);
  if (!match) throw new Error(`Missing width data: ${pattern}`);
  return match[1];
};
const literal = (pattern) => new Script(`(${read(pattern)})`).runInNewContext();
const emojiSource = read(/var emoji_regex_default = \(\) => \{\s+return \/([^\n]+)\/g;/);
const narrowEmoji = literal(/var narrowEmojiRegexp = (\/[^\n]+\/);/);
const zeroWidth = literal(/var zeroWidthMarkRegex = (\/[^\n]+\/u);/);
const wide = [
  ...literal(/var fullwidthRanges = (\[[^\n]+\]);/),
  ...literal(/var wideRanges = (\[[^\n]+\]);/),
];

function rangesFor(predicate) {
  const ranges = [];
  for (let cp = 0; cp <= 0x10ffff; cp++) {
    if (!predicate(cp)) continue;
    if (ranges.at(-1)?.[1] === cp - 1) ranges.at(-1)[1] = cp;
    else ranges.push([cp, cp]);
  }
  return ranges;
}

// The bundled emoji regexp has only UTF-16 literals, positive character
// classes, noncapturing groups, alternation and greedy optional atoms.
let position = 0;
function codeUnit() {
  const token = emojiSource[position++];
  if (token !== '\\') return token.charCodeAt(0);
  const escape = emojiSource[position++];
  const length = { x: 2, u: 4 }[escape];
  if (!length) throw new Error(`Unsupported escape: ${escape}`);
  const value = Number.parseInt(emojiSource.slice(position, position + length), 16);
  position += length;
  return value;
}

function alternation() {
  const alternatives = [];
  do {
    const sequence = [];
    while (position < emojiSource.length && !')|'.includes(emojiSource[position])) {
      let atom;
      const token = emojiSource[position];
      if (token === '[') {
        position++;
        const ranges = [];
        while (emojiSource[position] !== ']') {
          const start = codeUnit();
          const end = emojiSource[position] === '-' ? (position++, codeUnit()) : start;
          ranges.push([start, end]);
        }
        position++;
        atom = { ranges };
      } else if (emojiSource.startsWith('(?:', position)) {
        position += 3;
        atom = alternation();
        if (emojiSource[position++] !== ')') throw new Error('Unclosed group');
      } else {
        if ('(.^$+?*{}]'.includes(token)) throw new Error(`Unsupported token: ${token}`);
        const unit = codeUnit();
        atom = { ranges: [[unit, unit]] };
      }
      if (emojiSource[position] === '?') {
        position++;
        atom = { alternatives: [[atom], []] };
      }
      sequence.push(atom);
    }
    alternatives.push(sequence);
  } while (emojiSource[position] === '|' && ++position);
  return { alternatives };
}

const pattern = alternation();
if (position !== emojiSource.length) throw new Error('Incomplete emoji regexp');

// Build an ordered NFA, then determinize it. An accepting thread cuts off
// lower-priority alternatives while higher-priority threads may still consume
// input. This preserves JS alternation and greedy optional matching.
const nfa = [{ accept: true }];
function compile(atom, next) {
  if (atom.ranges) {
    return nfa.push({ ranges: atom.ranges, next }) - 1;
  }
  const branches = atom.alternatives.map((sequence) =>
    sequence.reduceRight((continuation, part) => compile(part, continuation), next),
  );
  return branches.length === 1 ? branches[0] : nfa.push({ branches }) - 1;
}

function closure(entries) {
  const result = [];
  const seen = new Set();
  const stack = [...entries].reverse();
  while (stack.length > 0) {
    const index = stack.pop();
    if (seen.has(index)) continue;
    seen.add(index);
    const node = nfa[index];
    if (node.branches) {
      stack.push(...[...node.branches].reverse());
    } else {
      result.push(index);
      if (node.accept) break;
    }
  }
  return result;
}

const states = [];
const stateIndices = new Map();
function stateFor(entries) {
  const threads = closure(entries);
  const key = threads.join(',');
  if (!stateIndices.has(key)) stateIndices.set(key, states.push({ threads }) - 1);
  return stateIndices.get(key);
}

stateFor([compile(pattern, 0)]);
const edges = [];
for (const state of states) {
  const threads = state.threads.map((index) => nfa[index]).filter((node) => !node.accept);
  const boundaries = [...new Set(threads.flatMap(({ ranges }) =>
    ranges.flatMap(([start, end]) => [start, end + 1]),
  ))].sort((a, b) => a - b);
  const offset = edges.length;
  for (let index = 0; index + 1 < boundaries.length; index++) {
    const start = boundaries[index];
    const end = boundaries[index + 1] - 1;
    const entries = threads
      .filter(({ ranges }) => ranges.some(([first, last]) => first <= start && start <= last))
      .map(({ next }) => next);
    if (entries.length === 0) continue;
    const next = stateFor(entries);
    const previous = edges.at(-1);
    if (edges.length > offset && previous[1] + 1 === start && previous[2] === next) {
      previous[1] = end;
    } else {
      edges.push([start, end, next]);
    }
  }
  state.row = [offset, edges.length, state.threads.at(-1) === 0];
}

function table(name, type, entries) {
  return `pub(super) const ${name}: &[${type}] = &[\n`
    + entries.map((row) => `    (${row.map((value) =>
      typeof value === 'number' && value >= 100_000
        ? `${Math.trunc(value / 1_000)}_${String(value % 1_000).padStart(3, '0')}`
        : value,
    ).join(', ')}),\n`).join('')
    + '];\n';
}

const output = [
  `//! Generated by tools/parity/doc-width-table.mjs from Prettier 3.10.1 doc.js and Unicode ${process.versions.unicode}.\n`,
  table('EMOJI_STATES', '(usize, usize, bool)', states.map(({ row }) => row)),
  table('EMOJI_EDGES', '(u16, u16, usize)', edges),
  table('NARROW_EMOJI', '(u32, u32)', rangesFor((cp) => narrowEmoji.test(String.fromCodePoint(cp)))),
  table('ZERO_WIDTH_MARK', '(u32, u32)', rangesFor((cp) => zeroWidth.test(String.fromCodePoint(cp)))),
  table('WIDE', '(u32, u32)', rangesFor((cp) => {
    for (let i = 0; i < wide.length; i += 2) {
      if (wide[i] <= cp && cp <= wide[i + 1]) return true;
    }
    return false;
  })),
].join('\n');

writeFileSync(new URL('../../crates/oxyaml_ide/src/formatting/doc/width_data.rs', import.meta.url), output);
