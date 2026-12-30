// Puts working islands on the page: every `<div class="isle" data-scene="…">` gets one.
import { load, paint, type Engine } from './canvas';
import { theme } from './theme';

/** Width of the app's own window in its units; the island sits in the middle of it. */
const FULL = 668;
export const TABS = ['home', 'music', 'tasks', 'focus', 'water', 'shelf', 'controls', 'discord'];
export const SCENES = ['music', 'timer', 'call', 'download', 'idle', 'own'];
/** In the order of `Slot::ALL` in src/modules/slots.rs. */
const SLOTS = ['clock', 'date', 'battery', 'devices', 'weather', 'event', 'task', 'water', 'focus', 'cpu', 'ram', 'net', 'ailimit', 'eyes', 'nothing'];
const STYLES = ['edge', 'pill', 'bar'];
export const ALERTS = ['volume', 'headphones', 'charging', 'download', 'caps', 'message', 'offline', 'water'];

const calm = matchMedia('(prefers-reduced-motion: reduce)');
const utf8 = new TextEncoder();
const all: Isle[] = [];

export class Isle extends EventTarget {
  private i: number;
  private c: CanvasRenderingContext2D;
  private touch: HTMLElement;
  private input: HTMLInputElement;
  private say: HTMLElement;
  private seen = false;
  private next = 0;
  private fit = 1;
  private w = 0;
  private box = '';
  private was = 0;
  private byTouch = false;

  constructor(private x: Engine, private host: HTMLElement) {
    super();
    this.i = x.create(Math.max(0, SCENES.indexOf(host.dataset.scene ?? 'idle')));
    const canvas = document.createElement('canvas');
    canvas.setAttribute('aria-hidden', 'true');
    this.touch = Object.assign(document.createElement('div'), { className: 'touch' });
    this.input = Object.assign(document.createElement('input'), { type: 'text', tabIndex: -1, autocomplete: 'off', spellcheck: false, maxLength: 80 });
    this.input.setAttribute('autocapitalize', 'off');
    this.input.setAttribute('aria-label', 'Type here');
    this.say = Object.assign(document.createElement('span'), { className: 'sr' });
    this.say.setAttribute('role', 'status');
    host.replaceChildren(canvas, this.touch);
    this.c = canvas.getContext('2d')!;
    if (host.dataset.still === undefined) this.listen();
    else this.touch.remove();
    if (host.dataset.tab) x.hold_tab(this.i, TABS.indexOf(host.dataset.tab));
    new ResizeObserver(() => this.size()).observe(host);
    new IntersectionObserver(([e]) => { this.seen = e.isIntersecting; this.wake(); }, { rootMargin: '80px' }).observe(host);
    this.size();
    all.push(this);
  }

  private size() {
    const dpr = Math.min(devicePixelRatio || 1, 2.5), { clientWidth: w, clientHeight: h } = this.host;
    this.w = w;
    const c = this.c.canvas;
    if (c.width !== Math.round(w * dpr) || c.height !== Math.round(h * dpr)) Object.assign(c, { width: Math.round(w * dpr), height: Math.round(h * dpr) });
    this.wake(true);
  }

  wake(now = false) {
    this.next = 0;
    if (now) this.frame(performance.now());
    run();
  }

  /** Draws if it is time to. Returns when to look again. */
  frame(t: number): number {
    if (!this.seen || !this.w) return Infinity;
    if (t < this.next) return this.next;
    this.next = t + this.x.tick(this.i) - 4;
    const [left, top, w, h] = [0, 1, 2, 3].map((n) => this.x.bound(this.i, n));
    // On a narrow screen the open panel shrinks to fit; the resting island keeps its size.
    this.fit = Math.min(innerHeight > 620 ? Number(this.host.dataset.zoom ?? 1) : 1, (this.w / 2 - 14) / Math.max(FULL / 2 - left, left + w - FULL / 2));
    const px = this.c.canvas.width / this.w * this.fit;
    paint(this.x, this.i, this.c, px, (this.c.canvas.width - FULL * px) / 2);
    const box = [(this.w - FULL * this.fit) / 2 + left * this.fit, top * this.fit, w * this.fit, h * this.fit].map((v) => v.toFixed(1)).join();
    if (box !== this.box) {
      this.box = box;
      const [l, , bw, bh] = box.split(',');
      Object.assign(this.touch.style, { left: `${l}px`, width: `${bw}px`, height: `${bh}px` });
    }
    this.sync();
    return this.next;
  }

  private sync() {
    const f = this.x.flags(this.i);
    if (f === this.was) return;
    const gone = this.was & ~f, came = f & ~this.was;
    this.was = f;
    this.touch.style.cursor = f & 1 ? 'pointer' : 'default';
    if (came & 2) { this.input.hidden = false; if (!this.byTouch || document.activeElement === this.touch) this.input.focus({ preventScroll: true }); }
    if (gone & 2) { const had = document.activeElement === this.input; this.input.value = ''; if (had) this.touch.focus({ preventScroll: true }); }
    if ((came | gone) & 8) { this.touch.setAttribute('aria-expanded', String(!!(f & 8))); this.dispatchEvent(new Event('toggle')); }
  }

  private at(e: PointerEvent | WheelEvent): [number, number] {
    const r = this.host.getBoundingClientRect();
    return [(e.clientX - r.left - r.width / 2) / this.fit + FULL / 2, (e.clientY - r.top) / this.fit];
  }

  private listen() {
    const { x, i, touch, input } = this;
    touch.tabIndex = 0;
    touch.setAttribute('role', 'button');
    touch.setAttribute('aria-expanded', 'false');
    touch.setAttribute('aria-label', 'Inkpill, working. Enter opens it, arrow keys move around, Escape closes it.');
    touch.append(input, this.say);
    const send = (kind: number, e: PointerEvent) => { x.pointer(i, kind, ...this.at(e)); this.wake(kind === 2); };
    touch.addEventListener('pointermove', (e) => { if (e.pointerType !== 'touch' || e.buttons) send(0, e); });
    touch.addEventListener('pointerdown', (e) => {
      if (e.button) return;
      this.byTouch = e.pointerType === 'touch';
      touch.setPointerCapture(e.pointerId);
      send(1, e);
    });
    touch.addEventListener('pointerup', (e) => {
      if (e.button) return;
      send(2, e);
      this.dispatchEvent(new Event('use'));
      // A click can fill the box in (a suggested command), and it took the focus off it.
      if (x.flags(i) & 2) { input.hidden = false; input.value = this.read(x.typed(i)); input.focus({ preventScroll: true }); }
    });
    touch.addEventListener('pointercancel', () => { x.pointer(i, 2, -99, -99); this.wake(); });
    touch.addEventListener('pointerleave', (e) => { if (e.pointerType !== 'touch') send(3, e); });
    // A finger never leaves; tapping anywhere else closes the panel instead.
    document.addEventListener('pointerdown', (e) => { if (e.pointerType === 'touch' && !touch.contains(e.target as Node)) send(3, e); });
    touch.addEventListener('wheel', (e) => { if (!e.ctrlKey && x.wheel(i, e.deltaY < 0 ? 1 : 0)) { e.preventDefault(); this.wake(); } }, { passive: false });
    const KEYS: Record<string, number> = { ArrowDown: 0, ArrowUp: 1, ArrowRight: 2, ArrowLeft: 3, Enter: 4, ' ': 4, Escape: 5 };
    touch.addEventListener('keydown', (e) => {
      const typing = e.target === input, k = KEYS[e.key];
      if (k === undefined || e.ctrlKey || e.altKey || e.metaKey || (typing && !['Enter', 'Escape', 'ArrowUp', 'ArrowDown'].includes(e.key))) return;
      e.preventDefault();
      x.key(i, k);
      if (typing) input.value = x.flags(i) & 2 ? this.read(x.typed(i)) : '';
      this.wake(true);
      if (!typing) this.say.textContent = this.read(x.label(i));
      this.dispatchEvent(new Event('use'));
    });
    input.addEventListener('input', () => { x.type_text(i, this.put(input.value)); this.wake(); });
    input.addEventListener('blur', () => { if (x.flags(i) & 2) { x.key(i, 5); this.wake(); } });
    touch.addEventListener('blur', () => { if (!touch.contains(document.activeElement) && x.flags(i) & 8 && !touch.matches(':hover')) setTimeout(() => { if (!touch.contains(document.activeElement)) { x.key(i, 5); this.wake(); } }); });
  }

  private read(n: number) {
    return new TextDecoder().decode(new Uint8Array(this.x.memory.buffer, this.x.buffer(), n));
  }

  private put(s: string) {
    let b = utf8.encode(s);
    while (b.length > 256) b = utf8.encode(s = s.slice(0, -1));
    new Uint8Array(this.x.memory.buffer, this.x.buffer(), 256).set(b);
    return b.length;
  }

  /** Types `s` into the search box on Home. */
  ask(s: string) {
    this.byTouch = matchMedia('(pointer: coarse)').matches;
    this.x.ask(this.i, this.put(s));
    this.input.value = s;
    this.wake(true);
  }
  alert(name: string) { this.x.alert(this.i, ALERTS.indexOf(name)); this.wake(true); }
  /** One moment of the day on the home page. */
  moment(n: number) { this.x.moment(this.i, n); this.wake(true); }
  home(on: boolean) { this.x.show_home(this.i, on ? 1 : 0); this.wake(true); }
  /** What it shows at rest: `place` is 0 left, 1 centre, 2 right. */
  slot(place: number, name: string) { this.x.slot(this.i, place, SLOTS.indexOf(name)); this.wake(true); }
  style(name: string) { this.x.style(this.i, STYLES.indexOf(name)); this.wake(true); }
  tab(name: string) { this.x.hold_tab(this.i, TABS.indexOf(name)); this.wake(true); }
  get current() { return TABS[this.x.tab(this.i)]; }
  get open() { return !!(this.x.flags(this.i) & 8); }
  fonts() { this.x.fonts_ready(this.i); this.wake(true); }
}

let raf = 0, timer = 0;
function run() {
  if (raf || document.hidden) return;
  clearTimeout(timer);
  raf = requestAnimationFrame((t) => {
    raf = 0;
    const next = Math.min(...all.map((s) => s.frame(t)));
    if (next === Infinity) return;
    // Resting islands change a few times a second at most, so most frames need nothing.
    if (next - t < 20) run();
    else timer = window.setTimeout(run, next - t);
  });
}
document.addEventListener('visibilitychange', run);

/** Starts the app's code. What it returns puts an island in `host`. */
export async function islands(): Promise<(host: HTMLElement) => Isle> {
  const x = await load();
  const motion = () => x.reduced_motion(calm.matches ? 1 : 0);
  motion();
  calm.addEventListener('change', motion);
  x.light(theme() === 'light' ? 1 : 0);
  document.addEventListener('theme', () => {
    x.light(theme() === 'light' ? 1 : 0);
    all.forEach((s) => s.wake(true));
  });
  return (host) => {
    const s = new Isle(x, host);
    document.fonts.ready.then(() => s.fonts());
    return s;
  };
}
