// Version, size, hash and changelog come from GitHub each time a page opens, so a new release needs
// no new deploy. Without an answer the page keeps the text it was built with; its links always lead
// to the newest files.
interface Asset { name: string; size: number; digest?: string | null }
interface Release { tag_name: string; published_at: string; body: string | null; draft: boolean; prerelease: boolean; assets: Asset[] }

const API = 'https://api.github.com/repos/Upr1s1ng/inkpill/releases';
const HASH = /^sha256:([0-9a-f]{64})$/;

async function ask<T>(url: string): Promise<T> {
  const r = await fetch(url, {
    headers: { accept: 'application/vnd.github+json' },
    referrerPolicy: 'no-referrer',
    signal: AbortSignal.timeout(10_000),
  });
  if (!r.ok) throw new Error(String(r.status));
  return r.json();
}
const set = (root: ParentNode, sel: string, text: string) => {
  for (const e of root.querySelectorAll(sel)) e.textContent = text;
};
const version = (r: Release) => r.tag_name.replace(/^v/, '');
const day = (iso: string) => new Date(iso).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' });
const el = (tag: string, text = '', cls = '') => Object.assign(document.createElement(tag), { textContent: text, className: cls });

function showLatest(rel: Release) {
  set(document, '[data-version]', version(rel));
  set(document, '[data-date]', `, released ${day(rel.published_at)}`);
  for (const box of document.querySelectorAll<HTMLElement>('[data-file]')) {
    const a = rel.assets.find((x) => x.name === box.dataset.file);
    if (!a) continue;
    set(box, '[data-size]', `${(a.size / 1e6).toFixed(2)} MB`);
    const hash = HASH.exec(a.digest ?? '')?.[1];
    const copy = box.querySelector<HTMLButtonElement>('[data-copy]');
    if (!hash || !copy) continue;
    set(box, '[data-hash]', hash);
    copy.dataset.copy = hash;
    copy.hidden = false;
  }
}

/** Release notes are plain lists with `code` in them. Everything goes in as text, never as HTML. */
function notes(md: string): HTMLElement {
  const prose = el('div', '', 'prose');
  let list: HTMLElement | null = null;
  for (const line of md.split(/\r?\n/)) {
    if (!line.trim()) continue;
    const item = /^\s*[-*]\s+(.*)$/.exec(line);
    if (item && !list) prose.append((list = el('ul')));
    if (!item) list = null;
    const to = el(item ? 'li' : 'p');
    (item ? item[1] : line).split('`').forEach((part, i) => to.append(i % 2 ? el('code', part) : part));
    (list ?? prose).append(to);
  }
  return prose;
}

/** Puts releases that are newer than this build on top of the changelog. */
function addNewer(log: HTMLElement, all: Release[]) {
  const newest = log.querySelector('section')!;
  for (const r of all) {
    const v = version(r);
    if (`v${v}` === newest.id) break;
    if (r.draft || r.prerelease) continue;
    const part = el('section');
    part.id = `v${v}`;
    const head = el('div');
    const h = el('h2');
    h.append(Object.assign(el('a', v, 'anchor'), { href: `#v${v}` }));
    const when = el('p', '', 'small');
    when.style.marginTop = '8px';
    when.append(Object.assign(el('time', day(r.published_at)), { dateTime: r.published_at }));
    head.append(h, when);
    part.append(head, notes(r.body ?? ''));
    newest.before(part);
  }
}

try {
  const log = document.querySelector<HTMLElement>('[data-log]');
  if (log) addNewer(log, await ask<Release[]>(`${API}?per_page=30`));
  else showLatest(await ask<Release>(`${API}/latest`));
} catch {
  set(document, '#live', 'Couldn’t reach GitHub for the version, sizes and hashes. The links above still lead to the newest files.');
}
export {};
