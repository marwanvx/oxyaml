import { execFileSync } from 'node:child_process';
import { pathToFileURL } from 'node:url';
import { resolve } from 'node:path';
import { defineCollection } from 'astro:content';
import { docsSchema, i18nSchema } from '@astrojs/starlight/schema';
import { i18nLoader } from '@astrojs/starlight/loaders';
import { pages, sourceFor } from './lib/docs.mjs';
import { repoRoot, repository } from './lib/project.mjs';

const docs = defineCollection({
  schema: docsSchema(),
  loader: {
    name: 'repository-documentation',
    async load({ store, parseData, renderMarkdown }) {
      store.clear();
      // Starlight renders this through its dedicated 404 route.
      const notFound = await parseData({
        id: '404',
        data: {
          title: 'Page not found',
          description: 'Find your way back to oxyaml and its documentation.',
          template: 'splash',
          draft: true,
          hero: { actions: [] },
          pagefind: false,
        },
      });
      store.set({ id: '404', data: notFound, rendered: { html: '' } });
      for (const page of pages) {
        const body = sourceFor(page);
        const date = execFileSync('git', ['log', '-1', '--format=%cs', '--', page.file], {
          cwd: repoRoot, encoding: 'utf8',
        }).trim();
        const data = await parseData({
          id: page.id,
          data: {
            title: page.title,
            description: page.description,
            editUrl: `${repository}/edit/main/${page.file}`,
            lastUpdated: new Date(date || execFileSync('git', ['show', '-s', '--format=%cs'], { cwd: repoRoot, encoding: 'utf8' }).trim()),
          },
        });
        store.set({
          id: page.id,
          data,
          body,
          rendered: await renderMarkdown(
            body.replace(/^#{1,3} .*\n+/, ''),
            { fileURL: pathToFileURL(resolve(repoRoot, page.file)) },
          ),
        });
      }
    },
  },
});

const i18n = defineCollection({ loader: i18nLoader(), schema: i18nSchema() });

export const collections = { docs, i18n };
