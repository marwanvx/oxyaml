import { readme, section } from './project.mjs';

const installation = section(readme, 'Installation');
export const installs = [
  ['Shell', 'Shell (Linux and macOS)', 0],
  ['PowerShell', 'PowerShell (Windows)', 0],
  ['Homebrew', 'Homebrew', 0],
  ['npm', 'npm', 0],
  ['pip', 'PyPI', 0],
  ['uv', 'PyPI', 2],
  ['Cargo', 'Cargo', 0],
].map(([label, method, index]) => {
  const row = installation.split('\n').find((line) => line.startsWith(`| ${method} |`));
  const command = Array.from(row?.matchAll(/`([^`]+)`/g) ?? [])[index]?.[1].replaceAll('\\|', '|');
  if (!command) throw new Error(`Missing README installation command for ${label}`);
  return { label, command };
});

export const ciExamples = ['GitHub Actions', 'pre-commit'].map((heading) => {
  const snippet = section(readme, heading, 3).match(/```yaml\n([\s\S]+?)\n```/)?.[1];
  if (!snippet) throw new Error(`Missing README example for ${heading}`);
  return snippet;
});
