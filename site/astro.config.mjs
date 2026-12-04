import { defineConfig } from 'astro/config';
import { unified } from '@astrojs/markdown-remark';
import starlight from '@astrojs/starlight';
import llms from 'starlight-llms-txt';
import { sidebar } from './src/lib/docs.mjs';
import { description, site } from './src/lib/project.mjs';
import remarkRepoLinks from './src/lib/remark-repo-links.mjs';

export default defineConfig({
  site,
  trailingSlash: 'always',
  devToolbar: { enabled: false },
  markdown: { processor: unified({ remarkPlugins: [remarkRepoLinks] }) },
  integrations: [
    starlight({
      title: 'oxyaml',
      description,
      defaultLocale: 'root',
      locales: { root: { label: 'English', lang: 'en' } },
      favicon: '/logo.svg',
      sidebar,
      expressiveCode: {
        defaultProps: { frame: 'none' },
        frames: { extractFileNameFromCode: false },
      },
      customCss: ['./src/styles/site.css'],
      components: {
        Head: './src/components/Head.astro',
        Header: './src/components/Header.astro',
        PageFrame: './src/components/PageFrame.astro',
        Hero: './src/components/Hero.astro',
        MarkdownContent: './src/components/MarkdownContent.astro',
        Footer: './src/components/DocsFooter.astro',
        PageTitle: './src/components/PageTitle.astro',
        ThemeProvider: './src/components/ThemeProvider.astro',
      },
      plugins: [llms()],
    }),
  ],
});
