// The page already holds the release that was current when the site was built.
// This asks GitHub for anything newer. If that fails, the built-in links still work.
const set = (root: ParentNode, sel: string, text: string) => {
  const e = root.querySelector(sel);
  if (e) e.textContent = text;
};
const FILE = 'https://github.com/Upr1s1ng/inkpill/releases/download/';

try {
  const r = await fetch('https://api.github.com/repos/Upr1s1ng/inkpill/releases/latest', {
    headers: { accept: 'application/vnd.github+json' },
    referrerPolicy: 'no-referrer',
  });
  if (!r.ok) throw new Error(String(r.status));
  const rel = await r.json();
  set(document, '[data-version]', String(rel.tag_name).replace(/^v/, ''));
  set(document, '[data-date]', `, released ${new Date(rel.published_at).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' })}`);
  for (const box of document.querySelectorAll<HTMLElement>('[data-file]')) {
    const a = rel.assets.find((x: { name: string }) => x.name === box.dataset.file);
    if (!a || !String(a.browser_download_url).startsWith(FILE)) continue;
    box.querySelector<HTMLAnchorElement>('[data-url]')!.href = a.browser_download_url;
    set(box, '[data-size]', `${(a.size / 1e6).toFixed(2)} MB`);
    const hash = /^sha256:([0-9a-f]{64})$/.exec(a.digest ?? '')?.[1];
    // Never leave an old hash beside a new file.
    set(box, '[data-hash]', hash ?? 'In SHA256SUMS.txt on GitHub');
    const copy = box.querySelector<HTMLButtonElement>('[data-copy]')!;
    copy.dataset.copy = hash ?? '';
    copy.hidden = !hash;
  }
} catch {
  set(document, '#live', 'Couldn’t reach GitHub to check for a newer version. The links above still work.');
}
export {};
