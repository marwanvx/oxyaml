import { relative, sep } from 'node:path';
import { repoRoot } from './project.mjs';
import { linkFromRepo } from './docs.mjs';

export default function remarkRepoLinks() {
  return (tree, file) => {
    const source = file.path && relative(repoRoot, file.path).split(sep).join('/');
    if (!source || source.startsWith('../')) return;

    function visit(node) {
      if (['link', 'image', 'definition'].includes(node.type)) node.url = linkFromRepo(node.url, source);
      node.children?.forEach(visit);
    }

    visit(tree);
  };
}
