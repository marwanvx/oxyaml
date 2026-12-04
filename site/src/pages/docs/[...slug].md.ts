import type { APIRoute, GetStaticPaths } from 'astro';
import { pages, sourceFor } from '../../lib/docs.mjs';

export const getStaticPaths = (() => pages.map((page) => ({
  params: { slug: page.id.slice('docs/'.length) },
  props: { body: sourceFor(page) },
}))) satisfies GetStaticPaths;

export const GET: APIRoute = ({ props }) =>
  new Response(props.body, { headers: { 'Content-Type': 'text/markdown; charset=utf-8' } });
