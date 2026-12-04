import { mkdirSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const { builders, printer, utils } = require(
  new URL('../oracle/node_modules/prettier/doc.js', import.meta.url).pathname,
);
const {
  align, breakParent, conditionalGroup, dedent, dedentToRoot, fill, group,
  hardline, hardlineWithoutBreakParent, ifBreak, indent, indentIfBreak, join,
  label, line, lineSuffix, lineSuffixBoundary, literalline,
  literallineWithoutBreakParent, markAsRoot, softline, trim,
} = builders;
const fixtures = new URL('../../crates/oxyaml_ide/tests/fixtures/doc/', import.meta.url);
mkdirSync(fixtures, { recursive: true });

function fixture(name, doc, { replaceEndOfLine, ...overrides } = {}) {
  const options = { printWidth: 40, tabWidth: 2, useTabs: false, endOfLine: 'lf', ...overrides };
  // Capture the input before propagateBreaks mutates its groups. Keep symbol
  // identities and non-finite numbers representable in JSON.
  const input = JSON.stringify({ doc, options, ...(replaceEndOfLine && { replaceEndOfLine }) }, (_, value) => {
    if (typeof value === 'symbol') return value.description;
    if (typeof value === 'number' && !Number.isFinite(value)) return { $number: String(value) };
    return value;
  });
  const built = replaceEndOfLine ? utils.replaceEndOfLine(doc) : doc;
  const { formatted } = printer.printDocToString(built, options);
  writeFileSync(new URL(name + '.json', fixtures), JSON.stringify({
    ...JSON.parse(input), formatted,
  }, null, 2) + '\n');
}

const parens = (contents) => ['(', indent([softline, contents]), softline, ')'];
const long = (length) => 'x'.repeat(length);
const id = Symbol('outer');
const unknown = Symbol('unknown');

fixture('string', 'one\ntwo\n');
fixture('nested-groups-flat', group(parens(group(parens(['a', line, 'b'])))));
fixture('nested-groups-break', group(parens(join([',', line], [
  group(parens(['a', line, 'b'])), group(parens([long(42), line, 'b'])),
]))));
fixture('rest-of-line', [group(['key:', line, long(34)]), ' END']);
fixture('nested-groups-width-80', group(parens(group(parens([long(45), line, 'b'])))), { printWidth: 80 });
fixture('forced-group-break', group(['a', line, 'b'], { shouldBreak: true }));
fixture('break-parent', group(['a', line, group(['b', breakParent]), line, 'c']));
fixture('break-parent-in-unused-branch', group(['a', line, ifBreak([breakParent, 'break'], 'flat')]));
fixture('hardline', group(['a  ', indent([hardline, 'b\t  ', hardline, 'c'])]), { tabWidth: 4 });
fixture('hardline-remeasure', group(['a', hardlineWithoutBreakParent, group([long(40), line, 'b']), line, 'tail']));
fixture('literal-without-break-parent', group(indent(['a ', literallineWithoutBreakParent, 'b', line, 'c'])));
fixture('literalline', indent(['a  ', literalline, 'b']));
fixture('literal-root', align('>>', markAsRoot(indent(['a', hardline, 'b ', literalline, 'c']))));
fixture('align-text-utf16', align('🎉', [hardline, group([long(36), line, 'abc'])]));
fixture('align-fractional-width', align(2.5, align(1.75, [hardline, group([long(34), line, 'b'])])));
fixture('dedent', indent(align(4, [hardline, 'a', dedent([hardline, 'b', align(0, align('', dedent(dedent([hardline, 'c']))))])])));
fixture('dedent-to-root', indent([hardline, 'a', dedentToRoot([hardline, 'b'])]));
fixture('dedent-to-marked-root', align(3, markAsRoot(indent([hardline, 'a', dedentToRoot([hardline, 'b'])]))));
fixture('tabs-alignment-flush', align(1, align(2, indent(align('>', align(3, [hardline, 'x']))))), { tabWidth: 4, useTabs: true });
fixture('group-with-explicit-states', [
  group('a', { expandedStates: [] }), hardline,
  group(long(41), { expandedStates: ['unused', ['alternate', line, 'state'], 'fallback'] }),
]);
fixture('conditional-middle', conditionalGroup([[long(50)], ['medium', line, 'b'], ['fallback']]));
fixture('conditional-last', conditionalGroup([[long(50)], [long(45)], ['fallback', line, 'b']]));
fixture('conditional-forced', conditionalGroup([['first'], ['last', line, 'b']], { shouldBreak: true }));
fixture('conditional-break-barrier', group(['a', line, conditionalGroup([
  ['first', line, 'state'], ['last', hardline, 'alt'],
]), line, 'b']));
fixture('conditional-nested-forced', conditionalGroup([
  ['a', line, conditionalGroup([['first', line, 'state'], ['short', line, 'last']], { shouldBreak: true }), line, 'b'],
  ['outer', line, 'fallback'],
]));
fixture('if-break-id-flat', [group(['a', line, 'b'], { id }), hardline, group([
  'c', line, ifBreak(long(40), 'flat', { groupId: id }),
])]);
fixture('if-break-id-broken', [group([long(40), line, 'b'], { id }), ifBreak('!', '?', { groupId: id }), ifBreak(' ordinary break')]);
fixture('if-break-unknown-at-fit', group(['a', line, ifBreak('broken', long(40), { groupId: unknown }), ifBreak('broken', 'flat')]));
fixture('indent-if-break-broken', [group(['a', line, 'b'], { id, shouldBreak: true }),
  indentIfBreak([line, 'indented'], { groupId: id }),
  indentIfBreak([line, 'plain'], { groupId: id, negate: true })]);
fixture('indent-if-break-flat', [group(['a', line, 'b'], { id }),
  indentIfBreak([line, 'plain'], { groupId: id }),
  indentIfBreak([line, 'indented'], { groupId: id, negate: true }),
  indentIfBreak([line, 'unknown'], { groupId: unknown })]);
fixture('fill-zero-one-two', [
  [], fill([]), fill([group(['a', line, 'b'])]), hardline,
  fill([group([long(40), line, 'b'])]), hardline,
  fill(['a', line]), hardline, fill([long(41), line]),
]);
fixture('fill-many', indent(fill(join(line, [long(20), long(19), long(15), long(43), 'end']))));
fixture('fill-must-be-flat', fill([group(['a', line, 'b'], { shouldBreak: true }), line, 'c']));
fixture('fill-remaining-measured', fill([group(['a', line, 'b']), line, group(['c', line, 'd']), line, long(40)]));
fixture('fill-inside-group', group(['[', fill(join(softline, [long(17), long(19), 'end'])), ']']));
fixture('suffix-hardline-order', ['a', lineSuffix(' # first'), '!', lineSuffix([' # next', lineSuffix(' (nested)')]), hardline, 'b']);
fixture('suffix-end', ['a', lineSuffix(' # first'), '!', lineSuffix(' # second')]);
fixture('unlimited-width', group([long(80), lineSuffix(' # one'), line, 'b', lineSuffixBoundary, 'c']), { printWidth: Infinity });
fixture('suffix-boundary-fit', group(['a', lineSuffix(' # one'), line, 'b', lineSuffixBoundary, line, 'c']));
fixture('suffix-boundary-direct', ['a', lineSuffix(' # one'), lineSuffixBoundary, 'b', lineSuffixBoundary, 'c']);
fixture('trim-print-and-fit', group([long(30) + '   ', '\t\t  ', trim, line, '123456789']));
fixture('trim-during-fit-with-pending-space', group([long(36) + '  ', line, trim, '', line, '123']));
fixture('trim-over-limit', group([long(40) + ' ', trim, line, '']));
fixture('join-label', group(join([',', line], [label('first', 'a'), label('', 'b'), 'c'])));
fixture('wide-at-boundary', [
  group([long(36), '漢', line, 'x']), hardline, group([long(37), '漢', line, 'x']),
]);
fixture('combining-exact', group([long(37), 'e\u0301\u20dd', line, 'x']));
fixture('emoji-at-boundary', [
  group([long(35), '🧑🏽‍🤝‍🧑🏻©', line, 'x']), hardline,
  group([long(35), '🧑🏽‍🤝‍🧑🏻©\uFE0F', line, 'x']),
]);
fixture('emoji-flag-keycap-exact', group([long(34), '🇪🇬1️⃣', line, 'x']));
fixture('emoji-narrow-exact', group([long(37), '🕊', line, 'x']));
fixture('numeric-space-controls', group([long(36), 'Ａ\t\u007f', line, '\u007f']));
fixture('width-emoji-separate-docs', group([long(36), '©', '\uFE0F', line, 'x']));
fixture('replace-end-of-line', group(indent(['a\nb\n', ifBreak('c\nd', 'e\nf'), line, 'g'])), { replaceEndOfLine: true });
