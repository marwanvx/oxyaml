// Category "style-diagnostics": the diagnostics category with yls's optional validators on (yaml.style.flowMapping and
// flowSequence "forbid", yaml.keyOrdering true), which the default settings leave off. Same run() as diagnostics.
// On exit it prints how many style diagnostics each server produced, so a run where the settings did not apply shows.
import { defaultSettings } from '../../lsp/client.mjs';
import diagnostics from './diagnostics.mjs';

export const styleYamlSettings = { style: { flowMapping: 'forbid', flowSequence: 'forbid' }, keyOrdering: true };

const CODES = new Set(['flowMap', 'flowSeq', 'mapKeyOrder']);
const seen = new Map(); // role -> count
process.on('exit', () => {
  for (const [role, n] of seen) console.error('style-diagnostics ' + role + ': ' + n + ' style diagnostic(s)');
});

export default {
  ...diagnostics,
  name: 'style-diagnostics',
  settings() {
    const s = defaultSettings();
    Object.assign(s.yaml, styleYamlSettings);
    return s;
  },
  async run(ctx, input) {
    const result = await diagnostics.run(ctx, input);
    const n = (result.diagnostics ?? []).filter((d) => CODES.has(d.code)).length;
    seen.set(ctx.role, (seen.get(ctx.role) ?? 0) + n);
    return result;
  },
};
