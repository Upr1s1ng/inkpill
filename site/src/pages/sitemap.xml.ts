import type { APIRoute } from 'astro';
import { docs } from '../lib/repo';

const pages = ['/', '/features/', '/download/', '/changelog/', '/docs/', ...docs.map((d) => `/docs/${d.slug}/`), '/privacy/', '/code-signing/', '/about/', '/contributing/'];
export const GET: APIRoute = ({ site }) =>
  new Response(
    `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">${pages.map((p) => `<url><loc>${new URL(p, site).href}</loc></url>`).join('')}</urlset>\n`,
    { headers: { 'content-type': 'application/xml; charset=utf-8' } },
  );
