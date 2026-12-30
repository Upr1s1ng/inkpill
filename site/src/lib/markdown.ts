// Turns the repository's own Markdown into site pages, so the site cannot drift from the docs.
import { Marked, type Tokens } from 'marked';
import { getImage } from 'astro:assets';
import { REPO } from '../../site.config.mjs';
import { shots, light, frame } from './shots';

/** Where links inside the Markdown lead on this site. Anything else goes to GitHub. */
const LINKS: Record<string, string> = {
  '#features': '/features/',
  '#live-activities-push-peeks-from-scripts': '/docs/scripting/',
  '#install': '/docs/install/',
  '#optional-setup': '/docs/',
  '#link-discord': '/docs/discord/',
  '#link-spotify': '/docs/spotify/',
  '#build-from-source': '/download/#build',
  '#controls--shortcuts': '/features/#shortcuts',
  '#privacy--network-use': '/privacy/',
  '#ai-disclosure': '/about/',
  '#contributing': '/contributing/',
  'CONTRIBUTING.md': '/contributing/',
  'PRIVACY.md': '/privacy/',
  'CHANGELOG.md': '/changelog/',
  'docs/TROUBLESHOOTING.md': '/docs/troubleshooting/',
  'https://github.com/Upr1s1ng/inkpill/releases': '/download/',
};

export const esc = (s: string) =>
  s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!);

export const plain = (md: string) =>
  md
    .replace(/<[^>]+>/g, ' ')
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/[`*]/g, '')
    .replace(/\s+/g, ' ')
    .trim();

export const slug = (s: string) =>
  plain(s).toLowerCase().replace(/[^\p{L}\p{N}\s-]/gu, '').trim().replace(/\s+/g, '-');

/** The text under a heading, up to the next heading of the same or a higher level. Fails the build if it is gone. */
export function section(md: string, title: string): string {
  const out: string[] = [];
  let level = 0;
  let fence = false;
  for (const line of md.split(/\r?\n/)) {
    if (/^\s*```/.test(line)) fence = !fence;
    const h = fence ? null : /^(#+)\s+(.*)$/.exec(line);
    if (h && level && h[1].length <= level) break;
    if (h && !level && h[2].trim().startsWith(title)) {
      level = h[1].length;
      continue;
    }
    if (level) out.push(line);
  }
  if (!level) throw new Error(`Heading "${title}" is missing from the repository's Markdown`);
  return out.join('\n').trim();
}

/** Text before the first heading inside a section. */
export const intro = (md: string) => md.split(/^#+\s/m)[0].trim();

/** Rows of the first Markdown table in the text, as raw Markdown cells. */
export function table(md: string): string[][] {
  const t = new Marked().lexer(md).find((x) => x.type === 'table') as Tokens.Table | undefined;
  if (!t) throw new Error('Expected a table in the repository Markdown');
  return t.rows.map((r) => r.map((c) => c.text));
}

const href = (h: string) => LINKS[h] ?? (/^(https?:|#|\/)/.test(h) ? h : `${REPO}/blob/main/${h.replace(/^(\.\.?\/)+/, '')}`);

function parser(shift: number) {
  const seen = new Map<string, number>();
  const m = new Marked({ gfm: true });
  m.use({
    renderer: {
      heading({ tokens, depth, text }) {
        let id = slug(text);
        const n = seen.get(id) ?? 0;
        seen.set(id, n + 1);
        if (n) id += `-${n}`;
        const d = Math.min(6, Math.max(2, depth + shift));
        return `<h${d} id="${id}"><a class="anchor" href="#${id}">${this.parser.parseInline(tokens)}</a></h${d}>\n`;
      },
      link({ href: h, tokens }) {
        return `<a href="${esc(href(h))}">${this.parser.parseInline(tokens)}</a>`;
      },
      code({ text }) {
        return `<div class="code"><pre tabindex="0"><code>${esc(text)}</code></pre><button class="copy" type="button">Copy</button></div>\n`;
      },
      table(t) {
        const head = t.header.map((c) => plain(c.text));
        const cell = (c: Tokens.TableCell, i: number) => `<td data-l="${esc(head[i])}"><div>${this.parser.parseInline(c.tokens)}</div></td>`;
        return `<table class="stack"><thead><tr>${head.map((x) => `<th scope="col">${esc(x)}</th>`).join('')}</tr></thead><tbody>${t.rows
          .map((r) => `<tr>${r.map(cell).join('')}</tr>`)
          .join('')}</tbody></table>\n`;
      },
    },
  });
  return m;
}

/** Renders repository Markdown. `shift` moves heading levels so a page never skips one. */
export async function render(md: string, shift = 0): Promise<string> {
  let html = await parser(shift).parse(md);
  for (const m of [...html.matchAll(/<img src="docs\/screenshots\/([\w-]+)\.png" alt="([^"]*)"[^>]*>/g)]) {
    const { whole, style } = frame(m[1]);
    const pics = await Promise.all(([[light, 'on-light'], [shots, 'on-dark']] as const).map(async ([from, on]) => {
      const img = await getImage({ src: from[m[1]], width: 1000, format: 'webp' });
      return `<img class="${on}" loading="lazy" src="${img.src}" alt="${m[2]}" width="${img.attributes.width}" height="${img.attributes.height}">`;
    }));
    const pic = pics.join('');
    html = html.replace(m[0], whole ? `<span class="shot win">${pic}</span>` : `<span class="shot cut hang" style="${style}"><span class="in">${pic}</span></span>`);
  }
  return html;
}

export const inline = (md: string) => parser(0).parseInline(md) as string;
