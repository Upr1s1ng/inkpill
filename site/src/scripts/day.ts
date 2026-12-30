// The day on the home page: scrolling moves the clock, the sea and what the island is doing.
import { Water } from './water';
import type { Isle } from './isle';

const day = document.getElementById('day')!;
const stage = day.querySelector<HTMLElement>('.stage')!;
const moments = [...day.querySelectorAll<HTMLElement>('.moment')];
const times = [...day.querySelectorAll<HTMLButtonElement>('.times button')];
const pictures = [...stage.querySelectorAll<HTMLImageElement>('.by-day, .by-night')];
// How far into the night each moment is.
const DARK = [0, 0, 0.06, 0.62, 0.86, 1];
const N = moments.length;

let isle: Isle | undefined;
let now = -1, told = -1, dark = 0, wait = 0;
const water = new Water(stage, pictures, () => dark);

function place() {
  const r = day.getBoundingClientRect(), vh = innerHeight;
  if (r.bottom < 0 || r.top > vh) return;
  const p = Math.min(Math.max(-r.top / (r.height - stage.offsetHeight), 0), 1) * N;
  const n = Math.min(N - 1, Math.floor(p));
  // Holds during a moment, moves between two.
  const x = Math.min(Math.max(p - 0.5, 0), N - 1), i = Math.min(Math.floor(x), N - 2);
  const f = Math.min(Math.max((x - i - 0.2) / 0.6, 0), 1);
  dark = DARK[i] + (DARK[i + 1] - DARK[i]) * f * f * (3 - 2 * f);
  stage.style.setProperty('--dark', dark.toFixed(3));
  stage.classList.toggle('late', dark > 0.4);
  water.wake();
  if (n !== now) {
    now = n;
    moments.forEach((m, k) => m.classList.toggle('on', k === n));
    times.forEach((b, k) => (k === n ? b.setAttribute('aria-current', 'step') : b.removeAttribute('aria-current')));
  }
  // Only once it can be seen, and not for the ones flown past.
  if (isle && told !== now && r.top < vh * 0.4) {
    clearTimeout(wait);
    wait = window.setTimeout(() => { if (told !== now) isle!.moment((told = now)); }, 140);
  }
}

times.forEach((b, i) => b.addEventListener('click', () => {
  const r = day.getBoundingClientRect();
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
  scrollTo({ top: scrollY + r.top + ((i + 0.5) / N) * (r.height - stage.offsetHeight), behavior: still ? 'auto' : 'smooth' });
}));
addEventListener('scroll', place, { passive: true });
addEventListener('resize', place);
place();

export function begin(i: Isle) { isle = i; place(); }
