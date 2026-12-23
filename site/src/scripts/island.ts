import { clockText } from './command';

const $ = <T extends Element = HTMLElement>(s: string) => document.querySelector<T>(s)!;
const $$ = <T extends Element = HTMLElement>(s: string) => [...document.querySelectorAll<T>(s)];

export const isle = $('#isle');
export const calm = matchMedia('(prefers-reduced-motion: reduce)');
const demo = isle.hasAttribute('data-demo');
const panels = Object.fromEntries($$('.st').map((p) => [p.dataset.s!, p]));
const SHUT = 42;

/** What the closed island shows when nothing is interrupting it. */
let resting = 'idle';
let over = ''; // a peek or the volume, for a moment
let open = false;
let shown = 'idle';

// The app's own spring (src/state.rs): stiffness 380, damping 30.
const w = { v: 96, t: 96, s: 0 };
const h = { v: SHUT, t: SHUT, s: 0 };
const step = (x: typeof w, dt: number) => {
  for (let r = dt; r > 0; r -= 0.004) {
    const d = Math.min(r, 0.004);
    x.s += (380 * (x.t - x.v) - 30 * x.s) * d;
    x.v += x.s * d;
  }
  if (Math.abs(x.t - x.v) > 0.1 || Math.abs(x.s) > 0.2) return true;
  x.v = x.t;
  return false;
};
const paint = () => {
  isle.style.width = `${w.v}px`;
  isle.style.height = `${h.v}px`;
};
let raf = 0;
let last = 0;
const tick = (now: number) => {
  const dt = Math.min(0.05, Math.max(0.001, (now - last) / 1000));
  last = now;
  const a = step(w, dt);
  const b = step(h, dt);
  paint();
  raf = a || b ? requestAnimationFrame(tick) : 0;
};
export function fit() {
  const box = panels[shown].firstElementChild as HTMLElement;
  w.t = Math.min(innerWidth - 36, Math.max(96, box.offsetWidth));
  h.t = Math.max(SHUT, box.offsetHeight);
  if (calm.matches) {
    w.v = w.t;
    h.v = h.t;
    paint();
  } else if (!raf) {
    last = performance.now();
    raf = requestAnimationFrame(tick);
  }
}
function render() {
  const s = over || (open ? (resting === 'timer' ? 'timers' : 'panel') : resting);
  if (s !== shown) {
    shown = s;
    for (const [k, p] of Object.entries(panels)) {
      p.classList.toggle('on', k === s);
      if (k !== 'peek' && k !== 'idle') p.inert = k !== s;
    }
  }
  fit();
}
export const rest = (s: string) => {
  resting = s;
  render();
};
export function setOpen(o: boolean) {
  if (o === open || (o && resting === 'idle')) return;
  open = o;
  if (o) over = '';
  render();
}

let back = 0;
function brief(s: string, ms: number) {
  over = s;
  render();
  clearTimeout(back);
  back = window.setTimeout(() => {
    over = '';
    if (s === 'peek') $('#toast').textContent = '';
    render();
  }, ms);
}
/** A short alert, as the app shows for a finished download or a charger. */
export function peek(title: string, sub = '', color = '#3ecf8e') {
  $('#toast').innerHTML = '';
  const b = document.createElement('b');
  b.textContent = title;
  $('#toast').append(b, sub && ` ${sub}`);
  isle.style.setProperty('--pk', color);
  open = false;
  brief('peek', 2600);
}
export function volumePeek(v: number) {
  $('#vo').textContent = String(v);
  $('#lvl').style.setProperty('--p', String(v));
  if (!open) brief('volume', 1300);
}

let timer = 0;
let ends = 0;
let total = 0;
let after = 'idle';
export function startTimer(sec: number, label: string) {
  if (resting !== 'timer') after = resting;
  total = sec;
  ends = Date.now() + sec * 1000;
  for (const e of $$('[data-tl]')) e.textContent = label;
  const run = () => {
    const left = Math.max(0, Math.ceil((ends - Date.now()) / 1000));
    for (const e of $$('[data-tm]')) e.textContent = clockText(left);
    for (const e of $$('[data-ring]')) e.style.setProperty('--p', String((left / total) * 100));
    if (!left) {
      stopTimer();
      peek(`${label} is done`, '', '#ffc21a');
    }
  };
  clearInterval(timer);
  run();
  timer = window.setInterval(run, 250);
  over = '';
  rest('timer');
}
export function stopTimer() {
  clearInterval(timer);
  open = false;
  rest(after);
}
/** Song changes land behind a running timer. */
export const restMusic = () => (resting === 'timer' ? (after = 'music') : rest('music'));

const time = () => ($('#clock').textContent = new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }));
time();
setInterval(time, 5000);
fit();
document.fonts.ready.then(fit);
addEventListener('resize', fit);

// Things the page can really notice, so the island mentions them like the app would.
addEventListener('keyup', (e) => {
  if (e.key === 'CapsLock') peek(e.getModifierState('CapsLock') ? 'Caps Lock is on' : 'Caps Lock is off', '', '#6cc6ff');
});
addEventListener('offline', () => peek('Disconnected', 'You’re offline', '#ff5a36'));
addEventListener('online', () => peek('Connected', 'You’re back online'));
document.addEventListener('copy', () => peek('Copied'));

document.addEventListener('click', async (e) => {
  const b = (e.target as Element).closest<HTMLElement>('.copy, [data-copy]');
  if (!b) return;
  const text = b.dataset.copy ?? b.previousElementSibling?.textContent ?? '';
  try {
    await navigator.clipboard.writeText(text.trim());
    peek(b.dataset.say ?? 'Copied');
  } catch {
    peek('Copy failed', 'Select the text instead', '#ff5a36');
  }
});

if (demo) {
  isle.addEventListener('pointerenter', (e) => e.pointerType === 'mouse' && setOpen(true));
  isle.addEventListener('pointerleave', (e) => e.pointerType === 'mouse' && setOpen(false));
  isle.addEventListener('focusin', () => isle.matches(':focus-visible, :has(:focus-visible)') && setOpen(true));
  isle.addEventListener('focusout', (e) => !isle.contains(e.relatedTarget as Node) && !isle.matches(':hover') && setOpen(false));
  isle.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') setOpen(false);
    if (e.key === 'Enter' && e.target === isle) setOpen(!open);
  });
  let touch = false;
  isle.addEventListener('pointerdown', (e) => (touch = e.pointerType !== 'mouse'));
  isle.addEventListener('click', (e) => {
    if (touch && !(e.target as Element).closest('button, input, label')) setOpen(!open);
  });
  document.addEventListener('pointerdown', (e) => e.pointerType !== 'mouse' && !isle.contains(e.target as Node) && setOpen(false));
  $('#tplus').addEventListener('click', () => {
    ends += 60_000;
    total += 60;
  });
  $('#tstop').addEventListener('click', stopTimer);
}
