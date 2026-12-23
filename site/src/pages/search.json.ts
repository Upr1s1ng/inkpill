// Search index for the docs: one entry per heading.
import type { APIRoute } from 'astro';
import { docs, commandsMd, shortcutsMd } from '../lib/repo';
import { plain, slug } from '../lib/markdown';

const clean = (md: string) => plain(md.replace(/```\w*/g, ' ').replace(/^\s*\|?[\s:|-]+\|?\s*$/gm, ' ').replace(/^[>|\s]+|\|/gm, ' '));
export const GET: APIRoute = () => {
  const out: { t: string; p: string; u: string; x: string }[] = [];
  for (const d of docs) {
    let head = '';
    let body: string[] = [];
    let fence = false;
    const flush = () => {
      const x = clean(body.join('\n'));
      if (x || head) out.push({ t: head || d.title, p: d.title, u: `/docs/${d.slug}/${head ? `#${slug(head)}` : ''}`, x });
      body = [];
    };
    for (const line of d.md.split(/\r?\n/)) {
      if (/^\s*```/.test(line)) fence = !fence;
      const h = fence ? null : /^#+\s+(.*)$/.exec(line);
      if (!h) { body.push(line); continue; }
      flush();
      head = plain(h[1]);
    }
    flush();
  }
  out.push({ t: 'Command bar cheat sheet', p: 'Features', u: '/features/#commands', x: clean(commandsMd) });
  out.push({ t: 'Controls and shortcuts', p: 'Features', u: '/features/#shortcuts', x: clean(shortcutsMd) });
  return new Response(JSON.stringify(out), { headers: { 'content-type': 'application/json' } });
};
