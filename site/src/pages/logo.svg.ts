import type { APIRoute } from 'astro';
import { repoFile } from '../lib/project.mjs';

export const GET: APIRoute = () => new Response(repoFile('editors/vscode/images/icon.svg'), {
  headers: { 'Content-Type': 'image/svg+xml' },
});
