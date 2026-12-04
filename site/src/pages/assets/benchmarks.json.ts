import type { APIRoute } from 'astro';
import { repoFile } from '../../lib/project.mjs';

export const GET: APIRoute = () => new Response(repoFile('docs/assets/benchmarks.json'), {
  headers: { 'Content-Type': 'application/json' },
});
