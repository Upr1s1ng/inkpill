const $ = <T extends HTMLElement = HTMLElement>(s: string) => document.querySelector<T>(s)!;
const $$ = (s: string) => [...document.querySelectorAll<HTMLElement>(s)];

const isle = $('#isle');
const sea = $('#sea');
const demo = isle.hasAttribute('data-demo');
const calm = matchMedia('(prefers-reduced-motion: reduce)');
const LOOP = ['play', 'lyrics', 'volume', 'timer', 'alert'];
const LINES = ['All the windows glowing gold', "Every light's a story waiting", "Every street a road we've known"];
/** Closed width, open width, open height, accent. */
const SHAPE: Record<string, [number, number, number, string]> = {
  idle: [104, 104, 44, '#fff'],
  toast: [200, 200, 44, '#30e8a0'],
  play: [290, 340, 154, '#ff7d9c'],
  lyrics: [380, 400, 86, '#ff7d9c'],
  volume: [310, 350, 86, '#4dabff'],
  timer: [210, 330, 86, '#ffc42e'],
  alert: [320, 400, 104, '#30e8a0'],
};

let state = 'idle';
let open = false;
let playing = true;
let touched = 0;

// The app's own spring (src/state.rs): stiffness 380, damping 30.
const w = { v: 104, t: 104, s: 0 };
const h = { v: 44, t: 44, s: 0 };
const step = (x: typeof w, dt: number) => {
  for (let r = dt; r > 0; r -= 0.004) {
    const d = Math.min(r, 0.004);
    x.s += (380 * (x.t - x.v) - 30 * x.s) * d;
    x.v += x.s * d;
  }
  return Math.abs(x.t - x.v) > 0.1 || Math.abs(x.s) > 0.2;
};
const paint = () => {
  for (const e of [isle, sea]) {
    if (!e) continue;
    e.style.width = `${w.v}px`;
    e.style.height = `${h.v}px`;
  }
};
let raf = 0;
let last = 0;
const tick = (now: number) => {
  const dt = Math.min(0.05, Math.max(0.001, (now - last) / 1000));
  last = now;
  const a = step(w, dt);
  const b = step(h, dt);
  if (!a) w.v = w.t;
  if (!b) h.v = h.t;
  paint();
  raf = a || b ? requestAnimationFrame(tick) : 0;
};
const fit = () => {
  const [shut, wide, tall] = SHAPE[state];
  let width = open ? wide : shut;
  if (state === 'lyrics') width = Math.max($('#ly').offsetWidth + 128, open ? wide : 0);
  if (state === 'toast') width = $('#toast').scrollWidth + 60;
  w.t = Math.min(innerWidth - 40, width);
  h.t = open ? tall : 44;
  if (calm.matches) {
    w.v = w.t;
    h.v = h.t;
    paint();
  } else if (!raf) {
    last = performance.now();
    raf = requestAnimationFrame(tick);
  }
};

const panels = $$('.st');
const places = $$('.places button');
function show(s: string, byUser = false) {
  state = s;
  if (byUser) touched = Date.now();
  for (const p of panels) {
    p.classList.toggle('on', p.dataset.s === s);
    // The toast keeps its live region reachable for screen readers.
    if (p.dataset.s !== 'toast') p.inert = p.dataset.s !== s;
  }
  isle.style.setProperty('--ac', SHAPE[s][3]);
  for (const b of places) b.setAttribute('aria-pressed', String(b.dataset.s === s));
  fit();
}
function setOpen(o: boolean) {
  open = o && state !== 'idle' && state !== 'toast';
  isle.classList.toggle('open', open);
  fit();
}

let back = 0;
let before = 'idle';
/** A short message on the island, as the app does for alerts. */
export function notify(text: string) {
  if (state !== 'toast') before = state;
  $('#toast').textContent = text;
  setOpen(false);
  show('toast');
  clearTimeout(back);
  back = window.setTimeout(() => {
    $('#toast').textContent = '';
    show(before);
  }, 2200);
}

if (demo) {
  const next = () => show(LOOP[(LOOP.indexOf(state) + 1) % LOOP.length], true);
  let shut = 0;
  isle.addEventListener('pointerenter', (e) => e.pointerType === 'mouse' && setOpen(true));
  isle.addEventListener('pointerleave', (e) => e.pointerType === 'mouse' && setOpen(false));
  isle.addEventListener('focusin', () => setOpen(true));
  isle.addEventListener('focusout', (e) => !isle.contains(e.relatedTarget as Node) && setOpen(false));
  isle.addEventListener('click', (e) => {
    if ((e.target as Element).closest('button, input, label')) return;
    next();
    setOpen(true);
    clearTimeout(shut);
    if (!isle.matches(':hover') || matchMedia('(hover: none)').matches) shut = window.setTimeout(() => setOpen(false), 3000);
  });

  for (const b of places) {
    b.addEventListener('click', () => show(b.dataset.s!, true));
    b.addEventListener('pointerenter', (e) => e.pointerType === 'mouse' && show(b.dataset.s!, true));
  }

  const vol = $<HTMLInputElement>('#vol');
  const setVol = () => ($('#vo').textContent = vol.value);
  vol.addEventListener('input', setVol);
  isle.addEventListener('wheel', (e) => {
    e.preventDefault();
    if (state !== 'volume') show('volume', true);
    vol.valueAsNumber -= Math.sign(e.deltaY) * 4;
    setVol();
  }, { passive: false });

  $('#pp').addEventListener('click', (e) => {
    playing = !playing;
    (e.target as HTMLElement).textContent = playing ? 'Pause' : 'Play';
    isle.classList.toggle('paused', !playing);
  });

  // Each part of the page names the state that belongs to it.
  const io = new IntersectionObserver((es) => {
    const e = es.find((x) => x.isIntersecting);
    if (e && !open && state !== 'toast' && Date.now() - touched > 1500) show((e.target as HTMLElement).dataset.isle!);
  }, { rootMargin: '-45% 0px -45% 0px' });
  for (const s of $$('[data-isle]')) io.observe(s);

  // Lyrics
  let line = 1;
  let p = 0;
  const words = () => {
    $('#ly').textContent = LINES[line];
    $('#nx').textContent = `Next: ${LINES[(line + 1) % 3]}`;
    if (state === 'lyrics') fit();
  };
  words();
  if (!calm.matches) {
    setInterval(() => {
      if (state !== 'lyrics' || !playing || document.hidden) return;
      p += 2;
      if (p > 112) {
        p = 0;
        line = (line + 1) % 3;
        words();
      }
      $('#ly').style.setProperty('--p', String(p));
    }, 50);
  }
  let left = 252;
  setInterval(() => {
    left = left > 0 ? left - 1 : 300;
    $('#tm').textContent = `${Math.floor(left / 60)}:${String(left % 60).padStart(2, '0')}`;
    $('#rg').style.setProperty('--p', String(left / 3));
  }, 1000);
}

show('idle');
setOpen(false);
if (demo) setTimeout(() => state === 'idle' && show('play'), 700);
addEventListener('resize', fit);

document.addEventListener('click', async (e) => {
  const b = (e.target as Element).closest<HTMLElement>('.copy, [data-copy]');
  if (!b) return;
  const text = b.dataset.copy ?? b.previousElementSibling?.textContent ?? '';
  try {
    await navigator.clipboard.writeText(text.trim());
    notify(b.dataset.say ?? 'Copied');
  } catch {
    notify('Copy failed. Select the text instead.');
  }
});
