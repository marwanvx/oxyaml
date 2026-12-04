import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

export const site = 'https://oxyaml.velixsoft.net';
export const repository = 'https://github.com/marwanvx/oxyaml';
export const marketplace = 'https://marketplace.visualstudio.com/items?itemName=marwanvx.oxyaml';
export const kofi = 'https://ko-fi.com/W4Y52BT776';
export const title = 'The fast YAML language server';
export const description = 'A fast YAML language server and checker in Rust. Drop in for yaml-language-server with the same settings and schemas, without Node.js.';
export const repoRoot = resolve(process.cwd(), '..');
export const repoFile = (name) => readFileSync(resolve(repoRoot, name), 'utf8');
export const readme = repoFile('README.md');

export function section(markdown, heading, level = 2) {
  const marker = '#'.repeat(level);
  const lines = markdown.split('\n');
  const start = lines.indexOf(`${marker} ${heading}`);
  if (start === -1) throw new Error(`Missing Markdown heading: ${heading}`);
  const end = lines.findIndex((line, index) => index > start && /^#{1,6} /.test(line) && line.indexOf(' ') <= level);
  return lines.slice(start, end === -1 ? undefined : end).join('\n').trimEnd() + '\n';
}

export const installation = section(readme, 'Installation')
  .replace(/^\| <img src="docs\/assets\/icons\/[^"]+" height="16" alt=""> /gm, '| ');
