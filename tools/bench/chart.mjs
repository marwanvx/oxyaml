// Renders the README benchmark chart (light and dark SVG) from docs/assets/benchmarks.json.
// Usage: node tools/bench/chart.mjs
import fs from 'node:fs';

const root = new URL('../../', import.meta.url);
const data = JSON.parse(fs.readFileSync(new URL('docs/assets/benchmarks.json', root), 'utf8'));

const themes = {
  light: { bg: '#ffffff', text: '#0f172a', muted: '#64748b', grid: '#e2e8f0', ours: '#ea580c', theirs: '#94a3b8' },
  dark: { bg: '#0d1117', text: '#e6edf3', muted: '#8b949e', grid: '#30363d', ours: '#fb923c', theirs: '#6e7681' },
};
const panels = [
  { title: 'Edit → diagnostics', key: 'edit', unit: 'ms' },
  { title: 'Open → diagnostics', key: 'open', unit: 'ms' },
  { title: 'Peak memory', key: 'rss', unit: 'MB' },
];
const width = 760, left = 190, right = 120, barH = 26, gap = 10, panelGap = 30, top = 70;
const fmt = (v, unit) => (v >= 100 ? Math.round(v).toLocaleString('en-US') : String(v)) + ' ' + unit;
const esc = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;');

function render(t) {
  const big = data.big;
  let y = top;
  const out = [];
  for (const p of panels) {
    const ours = big.oxyaml[p.key], theirs = big.yls[p.key];
    const max = Math.max(ours, theirs);
    const scale = (width - left - right) / max;
    const factor = theirs / ours;
    out.push(`<text x="0" y="${y}" font-size="15" font-weight="600" fill="${t.text}">${esc(p.title)}</text>`);
    out.push(`<text x="${width}" y="${y}" font-size="13" text-anchor="end" fill="${t.ours}" font-weight="600">${factor >= 10 ? Math.round(factor) : factor.toFixed(1)}× ${p.key === 'rss' ? 'less' : 'faster'}</text>`);
    y += 12;
    for (const [name, value, color, bold] of [['oxyaml', ours, t.ours, true], ['yaml-language-server', theirs, t.theirs, false]]) {
      const w = Math.max(2, value * scale);
      out.push(`<text x="${left - 12}" y="${y + barH / 2 + 5}" font-size="14" text-anchor="end" fill="${t.text}"${bold ? ' font-weight="600"' : ''}>${name}</text>`);
      out.push(`<rect x="${left}" y="${y}" width="${w.toFixed(1)}" height="${barH}" rx="4" fill="${color}"/>`);
      out.push(`<text x="${left + w + 8}" y="${y + barH / 2 + 5}" font-size="14" fill="${t.text}">${fmt(value, p.unit)}</text>`);
      y += barH + gap;
    }
    y += panelGap;
  }
  const height = y + 10;
  const title = `Big file: ${data.big.lines.toLocaleString('en-US')} lines, ${data.big.documents.toLocaleString('en-US')} Kubernetes Deployments (lower is better)`;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${width + 40}" height="${height}" viewBox="-20 0 ${width + 40} ${height}" font-family="-apple-system,BlinkMacSystemFont,'Segoe UI',Helvetica,Arial,sans-serif">
<rect x="-20" y="0" width="${width + 40}" height="${height}" fill="${t.bg}" rx="8"/>
<text x="0" y="32" font-size="17" font-weight="700" fill="${t.text}">${esc(title)}</text>
${out.join('\n')}
</svg>
`;
}

for (const [name, t] of Object.entries(themes)) {
  fs.writeFileSync(new URL(`docs/assets/benchmark-${name}.svg`, root), render(t));
}
