import { islands } from './isle';

const all = <T extends HTMLElement>(s: string) => [...document.querySelectorAll<T>(s)];
const made = await islands();
const get = (id: string) => made.get(document.getElementById(id)!)!;
const peek = get('peek'), tour = get('tour');

all('[data-alert]').forEach((b) => b.addEventListener('click', () => peek.alert(b.dataset.alert!)));

function show() {
  all('#tabs button').forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.tab === tour.current)));
  all('[data-pane]').forEach((p) => (p.hidden = p.dataset.pane !== tour.current));
}
all('#tabs button').forEach((b) => b.addEventListener('click', () => { tour.tab(b.dataset.tab!); show(); }));
tour.addEventListener('use', show);
all('[data-ask]').forEach((b) => b.addEventListener('click', () => { tour.ask(b.dataset.ask!); show(); }));
