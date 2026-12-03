// Category "formatting": apply the formatter's edits to the original document.
import { createHash } from 'node:crypto';
import { outcome, variantClient, withDocument } from '../structure.mjs';

const formatOptions = {
  enable: true, // yls clears the default enable flag when yaml.format is supplied.
  singleQuote: true,
  bracketSpacing: false,
  proseWrap: 'always',
  printWidth: 40,
  trailingComma: false,
};

function applyEdits(text, edits) {
  // The client uses UTF-16 positions, which are also JavaScript string offsets.
  const starts = [0];
  for (const newline of text.matchAll(/\r\n|\r|\n/g)) starts.push(newline.index + newline[0].length);
  const offset = (p) => starts[p.line] + p.character;
  const ordered = edits.map(({ range, newText }) => ({
    start: offset(range.start), end: offset(range.end), newText,
  })).sort((a, b) => a.start - b.start || a.end - b.end);
  let result = '';
  let end = 0;
  for (const edit of ordered) {
    if (edit.start < end) throw new Error('overlapping formatting edits');
    result += text.slice(end, edit.start) + edit.newText;
    end = edit.end;
  }
  return result + text.slice(end);
}

async function format(ctx, client, input, tabSize) {
  const edits = await withDocument(client, input, async (c) => outcome(await c.request('textDocument/formatting', {
    textDocument: { uri: input.uri },
    options: { tabSize, insertSpaces: true },
  })));
  if (edits?.error) return edits;
  if (!edits?.length) return 'no-edit';
  const formatted = applyEdits(input.text, edits);
  if (ctx.set !== 'full') return formatted;
  return 'n=1 b=' + Buffer.byteLength(formatted) + ' sha256=' + createHash('sha256').update(formatted).digest('hex');
}

export default {
  name: 'formatting',
  perFile: true,
  concurrency: 8,
  async run(ctx, input) {
    const [custom, disabled] = await Promise.all([
      variantClient(ctx, 'custom-format', { yaml: { format: formatOptions } }),
      variantClient(ctx, 'disabled-format', { yaml: { format: { enable: false } } }),
    ]);
    const [defaultResult, customResult, disabledResult] = await Promise.all([
      format(ctx, ctx.client, input, 2),
      format(ctx, custom, input, 4),
      format(ctx, disabled, input, 2),
    ]);
    return { default: defaultResult, custom: customResult, disabled: disabledResult };
  },
};
