import type { APIRoute } from 'astro';
import { SITE_URL } from '../../site.config.mjs';

export const GET: APIRoute = ({ site }) =>
  new Response(`User-agent: *\nAllow: /\n${SITE_URL ? `\nSitemap: ${new URL('/sitemap.xml', site).href}\n` : ''}`, { headers: { 'content-type': 'text/plain; charset=utf-8' } });
