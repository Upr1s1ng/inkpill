// The switch in the header. `public/theme.js` has already set the page up before it was drawn.
export type Theme = 'light' | 'dark';
const root = document.documentElement;
const system = matchMedia('(prefers-color-scheme: dark)');
const buttons = [...document.querySelectorAll<HTMLButtonElement>('[data-switch]')];

export const theme = (): Theme => (root.dataset.theme as Theme | undefined) ?? (system.matches ? 'dark' : 'light');

function told() {
  const dark = theme() === 'dark';
  buttons.forEach((b) => b.setAttribute('aria-checked', String(dark)));
  document.querySelector('meta[name=theme-color]')?.setAttribute('content', getComputedStyle(document.querySelector('.hero') ?? document.body).backgroundColor);
  document.dispatchEvent(new Event('theme'));
}

function pick(t: Theme) {
  // Back on what the system says: follow the system again.
  if (t === (system.matches ? 'dark' : 'light')) {
    delete root.dataset.theme;
    try { localStorage.removeItem('theme'); } catch { /* storage may be off */ }
  } else {
    root.dataset.theme = t;
    try { localStorage.setItem('theme', t); } catch { /* it lasts until the page closes */ }
  }
  told();
}

buttons.forEach((b) => b.addEventListener('click', async () => {
  const t = theme() === 'dark' ? 'light' : 'dark';
  // Have the other sea ready, so the change doesn't show a gap.
  const seas = [...document.querySelectorAll<HTMLImageElement>(`.hero .on-${t} img`)];
  seas.forEach((i) => (i.loading = 'eager'));
  await Promise.race([Promise.allSettled(seas.map((i) => i.decode())), new Promise((r) => setTimeout(r, 700))]);
  if (!document.startViewTransition || matchMedia('(prefers-reduced-motion: reduce)').matches) return pick(t);
  document.startViewTransition(() => pick(t));
}));
system.addEventListener('change', told);
addEventListener('storage', (e) => {
  if (e.key !== 'theme') return;
  if (e.newValue === 'light' || e.newValue === 'dark') root.dataset.theme = e.newValue;
  else delete root.dataset.theme;
  told();
});
told();
