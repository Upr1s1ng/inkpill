import { Water } from './water';
import { theme } from './theme';
import { begin } from './day';
import { islands } from './isle';

const all = <T extends HTMLElement>(s: string) => [...document.querySelectorAll<T>(s)];
const hero = document.querySelector<HTMLElement>('.hero')!;
const sea = new Water(hero, ['light', 'dark'].map((t) => hero.querySelector<HTMLImageElement>(`.on-${t} img`)!), () => (theme() === 'dark' ? 1 : 0));
document.addEventListener('theme', () => sea.draw());

const made = await islands();
const get = (id: string) => made.get(document.getElementById(id)!)!;
const first = get('hero'), peek = get('peek'), tour = get('tour');
begin(get('today'));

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

all('[data-alert]').forEach((b) => b.addEventListener('click', () => peek.alert(b.dataset.alert!)));

function show() {
  all('#tabs button').forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.tab === tour.current)));
  all('[data-pane]').forEach((p) => (p.hidden = p.dataset.pane !== tour.current));
}
all('#tabs button').forEach((b) => b.addEventListener('click', () => { tour.tab(b.dataset.tab!); show(); }));
tour.addEventListener('use', show);
all('[data-ask]').forEach((b) => b.addEventListener('click', () => { tour.ask(b.dataset.ask!); show(); }));
