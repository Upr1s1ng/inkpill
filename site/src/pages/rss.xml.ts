import type { APIRoute } from 'astro';
import { versions } from '../lib/repo';
import { release } from '../lib/release';
import { render, esc } from '../lib/markdown';

export const GET: APIRoute = async ({ site }) => {
  const abs = (p: string) => new URL(p, site).href;
  const items = await Promise.all(
    versions.map(async (v) => {
      const html = (await render(v.md)).replace(/href="\//g, `href="${abs('/')}`);
      const url = abs(`/changelog/#v${v.version}`);
      const date = release.dates[v.version];
      return `<item><title>Inkpill ${v.version}</title><link>${url}</link><guid isPermaLink="false">inkpill-${v.version}</guid>${date ? `<pubDate>${new Date(date).toUTCString()}</pubDate>` : ''}<description>${esc(html)}</description></item>`;
    }),
  );
  return new Response(
    `<?xml version="1.0" encoding="UTF-8"?>\n<rss version="2.0" xmlns:atom="http://www.w3.org/2005/Atom"><channel><title>Inkpill releases</title><link>${abs('/changelog/')}</link><description>What changed in each version of Inkpill.</description><language>en</language><atom:link href="${abs('/rss.xml')}" rel="self" type="application/rss+xml"/>${items.join('')}</channel></rss>\n`,
    { headers: { 'content-type': 'application/rss+xml; charset=utf-8' } },
  );
};
