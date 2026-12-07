import { posix } from 'node:path';
import { installation, repository, repoFile, section } from './project.mjs';

export const groups = [
  { label: 'Getting started', pages: [
    ['introduction', 'Introduction', 'What oxyaml does in your editor and on the command line.', 'site/src/guide/introduction.md'],
    ['installation', 'Installation', 'Install oxyaml with a package manager, a native installer, or a prebuilt archive.', 'README.md', 'Installation'],
    ['quick-start', 'Quick start', 'Check your first YAML file and connect oxyaml to your editor.', 'site/src/guide/quick-start.md'],
  ] },
  { label: 'Editors', pages: [
    ['editors/vscode', 'VS Code', 'Use the oxyaml extension, the bundled binary, and the YAML schema picker.', 'editors/vscode/README.md', ['Features', 'Commands', 'Troubleshooting']],
    ['editors/open-vsx', 'Cursor, VSCodium & Windsurf', 'Install the oxyaml extension from Open VSX.', 'site/src/guide/open-vsx.md'],
    ['editors/neovim', 'Neovim', 'Configure oxyaml with nvim-lspconfig or Mason.', 'docs/editors/neovim.md'],
    ['editors/helix', 'Helix', 'Register oxyaml as the YAML language server in Helix.', 'docs/editors/helix.md'],
    ['editors/zed', 'Zed', 'Install and configure the oxyaml extension for Zed.', 'editors/zed/README.md', ['Install', 'Configuration']],
    ['editors/sublime', 'Sublime Text', 'Configure oxyaml with the Sublime Text LSP package.', 'docs/editors/sublime.md'],
    ['editors/emacs', 'Emacs', 'Configure oxyaml with Eglot or lsp-mode.', 'docs/editors/emacs.md'],
    ['editors/claude-code', 'Claude Code', 'Install the oxyaml-lsp plugin in Claude Code.', 'editors/claude-code/README.md', 'Install'],
  ] },
  { label: 'Migrating from Red Hat YAML', pages: [
    ['migration', 'Migrating from Red Hat YAML', 'Keep your YAML settings and switch the language server that uses them.', 'editors/vscode/README.md', 'Migrating from Red Hat YAML'],
  ], standalone: true },
  { label: 'Command line', pages: [
    ['cli', 'oxyaml check', 'Validate YAML files and directories or select a settings file.', 'README.md', 'Usage', 3],
    ['cli/exit-codes', 'Exit codes', 'Interpret validator results and command-line errors in scripts and CI.', 'README.md', 'Exit codes', 3],
    ['cli/output-formats', 'Output formats', 'Read diagnostics as text, JSON, or SARIF.', 'README.md', 'Output formats', 3],
    ['cli/config', '.oxyaml.toml', 'Configure the CLI with a TOML file shared by your repository.', 'site/src/guide/cli-config.md'],
  ] },
  { label: 'CI', pages: [
    ['ci/github-actions', 'GitHub Action', 'Use the oxyaml action to validate YAML on pushes and pull requests.', 'README.md', 'GitHub Actions', 3],
    ['ci/pre-commit', 'pre-commit', 'Run oxyaml on staged YAML files with the pre-commit hook.', 'README.md', 'pre-commit', 3],
    ['ci/gitlab-ci', 'GitLab CI', 'Check YAML in a GitLab CI pipeline.', 'site/src/guide/gitlab-ci.md'],
    ['ci/sarif', 'SARIF code scanning', 'Send oxyaml diagnostics to GitHub code scanning.', 'site/src/guide/sarif.md'],
    ['ci/kubernetes', 'Kubernetes and Helm', 'Validate Kubernetes manifests, custom resources and rendered Helm charts.', 'site/src/guide/kubernetes.md'],
  ] },
  { label: 'Configuration', pages: [
    ['configuration/settings', 'Settings reference', 'Look up VS Code extension settings and supported yaml.* options.', 'editors/vscode/README.md', 'Settings'],
    ['configuration/schemas', 'Schema associations', 'Map YAML files to local and remote schemas.', 'site/src/guide/schemas.md'],
    ['configuration/modelines', 'Modelines', 'Select a schema in a YAML document header.', 'site/src/guide/modelines.md'],
  ] },
  { label: 'Differences from yaml-language-server', pages: [
    ['differences', 'Differences from yaml-language-server', 'See how diagnostics, schema loading, and editor connections differ.', 'site/src/guide/differences.md'],
  ], standalone: true },
  { label: 'For editor integrators', pages: [
    ['lsp-extensions', 'LSP extensions', 'Integrate schema association, schema selection, and diagnostics with an editor.', 'docs/lsp-extensions.md'],
  ] },
  { label: 'Benchmarks', pages: [
    ['benchmarks', 'Benchmarks', 'Compare editor response times and peak memory use for oxyaml and yaml-language-server.', 'site/src/guide/benchmarks.md'],
  ], standalone: true },
  { label: 'FAQ', pages: [
    ['faq', 'FAQ', 'Answers about Rust, compatibility, supported platforms, parity testing, and bug reports.', 'site/src/guide/faq.md'],
  ], standalone: true },
];

function pageFromTuple([slug, title, description, file, headings, level]) {
  return { id: `docs/${slug}`, title, description, file, headings, level };
}

export const pages = groups.flatMap(({ pages }) => pages.map(pageFromTuple));
export const sidebar = groups.map(({ label, pages, standalone }) => {
  const items = pages.map((page) => {
    const { id, title } = pageFromTuple(page);
    return { label: title, slug: id };
  });
  return standalone ? items[0] : { label, items };
});

export function sourceFor(page) {
  if (page.id === 'docs/installation') return installation;
  const text = repoFile(page.file);
  if (!page.headings) return text;
  if (!page.headings) return text.replace(/^> \*\*Status:\*\* .* in this environment .*\n\n/gm, '');
  const content = [page.headings].flat().map((heading) => section(text, heading, page.level)).join('\n');
  if (['docs/editors/zed', 'docs/editors/claude-code'].includes(page.id)) {
    return `${content}\n[Local development on GitHub](${repository}/blob/main/${page.file}#${page.id.endsWith('/zed') ? 'local-development' : 'develop-locally'})\n`;
  }
  return content;
}

export function linkFromRepo(url, file) {
  if (!url || /^(?:[a-z][a-z\d+.-]*:|\/|#)/i.test(url)) return url;
  const [path, anchor = ''] = url.split('#');
  const target = posix.normalize(posix.join(posix.dirname(file), path));
  if (target === 'README.md' && ['install', 'installation'].includes(anchor)) return '/docs/installation/';
  if (target === 'docs/assets/benchmarks.json') return '/assets/benchmarks.json';
  const page = pages.find((item) => item.file === target && (anchor
    ? item.headings === anchor || (typeof item.headings === 'string' && item.headings.toLowerCase().replaceAll(' ', '-') === anchor)
    : !item.headings));
  if (page) return `/${page.id}/${anchor && !page.headings ? '#' + anchor : ''}`;
  return `${repository}/blob/main/${target}${anchor ? '#' + anchor : ''}`;
}
