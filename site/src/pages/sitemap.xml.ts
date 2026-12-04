import type { APIRoute } from 'astro';
import { pages } from '../lib/docs.mjs';
import { site } from '../lib/project.mjs';

export const GET: APIRoute = () => {
  const paths = ['/', ...pages.map((page) => `/${page.id}/`)];
  const urls = paths.map((path) => `  <url><loc>${site}${path}</loc></url>`).join('\n');
  return new Response(`<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${urls}\n</urlset>\n`, {
    headers: { 'Content-Type': 'application/xml; charset=utf-8' },
  });
};
