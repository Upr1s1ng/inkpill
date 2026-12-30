import { Water } from './water';
import { theme } from './theme';
import { begin } from './day';
import { idle } from './idle';
import { islands, type Isle } from './isle';

const all = <T extends HTMLElement>(s: string) => [...document.querySelectorAll<T>(s)];
const hero = document.querySelector<HTMLElement>('.hero')!;
const sea = new Water(hero, ['light', 'dark'].map((t) => hero.querySelector<HTMLImageElement>(`.on-${t} img`)!), () => (theme() === 'dark' ? 1 : 0));
document.addEventListener('theme', () => sea.draw());

const make = await islands();
const first = make(document.getElementById('hero')!);

// The others wait until they are nearly on screen, or until there is nothing better to do.
const later = [['today', begin], ['peek', alerts], ['tour', tabs], ['yours', own]] as [string, (s: Isle) => void][];
function bring(id: string) {
  const n = later.findIndex((l) => l[0] === id);
  if (n < 0) return;
  const [[, then]] = later.splice(n, 1);
  then(make(document.getElementById(id)!));
}
const near = new IntersectionObserver((seen) => seen.forEach((e) => { if (e.isIntersecting) { near.unobserve(e.target); bring(e.target.id); } }), { rootMargin: '60%' });
later.forEach(([id]) => near.observe(document.getElementById(id)!));
const next = () => { if (later.length) idle(() => { if (later.length) bring(later[0][0]); next(); }); };
setTimeout(next, 2500);

// It opens by itself once, so nobody has to guess that it does.
if (!matchMedia('(prefers-reduced-motion: reduce)').matches && scrollY < 80) {
  let mine = true;
  const nav = hero.querySelector('nav')!, spot = document.getElementById('hero')!;
  const end = () => { if (mine && first.open && !spot.querySelector('.touch:hover')) first.home(false); mine = false; };
  spot.addEventListener('pointerdown', () => (mine = false), { once: true });
  nav.addEventListener('pointerenter', end, { once: true });
  setTimeout(() => {
    if (!mine || first.open || scrollY > 80 || nav.contains(document.activeElement)) return void (mine = false);
    first.home(true);
    setTimeout(end, 3600);
  }, 1500);
}

function alerts(peek: Isle) {
  all('[data-alert]').forEach((b) => b.addEventListener('click', () => peek.alert(b.dataset.alert!)));
}

function tabs(tour: Isle) {
  const show = () => {
    all('#tabs button').forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.tab === tour.current)));
    all('[data-pane]').forEach((p) => (p.hidden = p.dataset.pane !== tour.current));
  };
  all('#tabs button').forEach((b) => b.addEventListener('click', () => { tour.tab(b.dataset.tab!); show(); }));
  tour.addEventListener('use', show);
  all('[data-ask]').forEach((b) => b.addEventListener('click', () => { tour.ask(b.dataset.ask!); show(); }));
}

function own(isle: Isle) {
  // A reload keeps what was picked in the boxes.
  all<HTMLSelectElement>('#slots select').forEach((s, place) => {
    const set = () => isle.slot(place, s.value);
    s.addEventListener('change', set);
    set();
  });
  all('#shape button').forEach((b) => b.addEventListener('click', () => {
    all('#shape button').forEach((o) => o.setAttribute('aria-pressed', String(o === b)));
    isle.style(b.dataset.shape!);
  }));
}
