// The other half of `engine/src/os/d2d.rs`: what the app draws with Direct2D, drawn on a canvas.
// The module also expects a bare WASI host; there is no file system here, so files just fail.
import url from '../engine/inkpill.wasm?url';

const TEXT = '"Segoe UI Variable Text","Segoe UI",system-ui,sans-serif';
const DISPLAY = '"Segoe UI Variable Display","Segoe UI",system-ui,sans-serif';
// Same order as `D2dRenderer::new` in the engine.
const FONTS = [
  `400 13px ${TEXT}`, `600 13px ${TEXT}`, `400 11.5px ${TEXT}`, `400 10px ${TEXT}`, `600 11.5px ${TEXT}`, `600 14.5px ${TEXT}`,
  `600 12.5px ${TEXT}`, `600 16.5px ${TEXT}`, `600 16px ${DISPLAY}`, `600 30px ${DISPLAY}`, `700 12.5px Consolas,ui-monospace,monospace`,
];
const K = 0.5523;

type Ctx = CanvasRenderingContext2D;
interface Layer { ctx: Ctx; opacity: number }

let mem: WebAssembly.Memory;
let ctx: Ctx;
// Device pixels per app unit, and where the app's origin sits.
let scale = 1, ox = 0;
let user = [1, 0, 0];
let radial: number[] | null = null;
const layers: Layer[] = [];
const spare: Ctx[] = [];
const pictures = new Map<number, HTMLCanvasElement>();
let nextPicture = 1;

const utf8 = new TextDecoder();
const str = (p: number, n: number) => utf8.decode(new Uint8Array(mem.buffer, p, n));
const colors = new Map<number, string>();
function css(c: number) {
  let s = colors.get(c);
  if (!s) {
    if (colors.size > 2000) colors.clear();
    s = `rgb(${c >>> 24} ${(c >>> 16) & 255} ${(c >>> 8) & 255} / ${(c & 255) / 255})`;
    colors.set(c, s);
  }
  return s;
}
const place = () => ctx.setTransform(scale * user[0], 0, 0, scale * user[0], ox + scale * user[1], scale * user[2]);
function setup(c: Ctx) {
  c.lineCap = 'round';
  c.lineJoin = 'round';
  c.textBaseline = 'alphabetic';
  c.textRendering = 'geometricPrecision';
  c.imageSmoothingQuality = 'high';
}

let font = -1;
const metrics: { up: number; down: number }[] = [];
function use(f: number) {
  if (font !== f) ctx.font = FONTS[font = f];
  return metrics[f] ??= (({ fontBoundingBoxAscent: up, fontBoundingBoxDescent: down }) => ({ up, down }))(ctx.measureText('x'));
}
/** The text, or as much of it as fits with an ellipsis. */
const trims = new Map<string, string>();
function trim(s: string, f: number, w: number) {
  const key = `${f} ${w.toFixed(1)} ${s}`;
  let t = trims.get(key);
  if (t === undefined) {
    t = s;
    if (ctx.measureText(s).width > w + 0.5) {
      const chars = [...s];
      let lo = 0, hi = chars.length;
      while (lo < hi) {
        const mid = (lo + hi + 1) >> 1;
        if (ctx.measureText(chars.slice(0, mid).join('').trimEnd() + '…').width <= w) lo = mid;
        else hi = mid - 1;
      }
      t = chars.slice(0, lo).join('').trimEnd() + '…';
    }
    if (trims.size > 1500) trims.clear();
    trims.set(key, t);
  }
  return t;
}

const canvas = {
  solid(c: number) { radial = null; ctx.fillStyle = ctx.strokeStyle = css(c); },
  linear(x0: number, y0: number, x1: number, y1: number, c0: number, c1: number) {
    radial = null;
    const g = ctx.createLinearGradient(x0, y0, x1, y1);
    g.addColorStop(0, css(c0));
    g.addColorStop(1, css(c1));
    ctx.fillStyle = ctx.strokeStyle = g;
  },
  radial(cx: number, cy: number, rx: number, ry: number, c0: number, c1: number) {
    radial = [cx, cy, rx, ry];
    const g = ctx.createRadialGradient(0, 0, 0, 0, 0, 1);
    g.addColorStop(0, css(c0));
    g.addColorStop(1, css(c1));
    ctx.fillStyle = g;
  },
  round_rect(x: number, y: number, w: number, h: number, r: number) {
    ctx.beginPath();
    if (w > 0 && h > 0) ctx.roundRect(x, y, w, h, Math.max(0, Math.min(r, w / 2, h / 2)));
  },
  ellipse(cx: number, cy: number, rx: number, ry: number) { ctx.beginPath(); ctx.ellipse(cx, cy, Math.max(rx, 0), Math.max(ry, 0), 0, 0, 7); },
  arc(cx: number, cy: number, r: number, a: number, b: number) { ctx.beginPath(); ctx.arc(cx, cy, r, a, b); },
  poly(p: number, n: number, close: number) {
    const v = new Float32Array(mem.buffer, p, n * 2);
    ctx.beginPath();
    for (let i = 0; i < n; i++) ctx.lineTo(v[i * 2], v[i * 2 + 1]);
    if (close) ctx.closePath();
  },
  // `top_edge_path` in the app: two ears that flare into the screen edge, round corners below.
  edge(x: number, y: number, w: number, h: number, b: number, e: number) {
    const r = x + w, d = y + h;
    ctx.beginPath();
    ctx.moveTo(x - e, y);
    ctx.bezierCurveTo(x - e * (1 - K), y, x, y + e * (1 - K), x, y + e);
    ctx.lineTo(x, d - b);
    ctx.bezierCurveTo(x, d - b * (1 - K), x + b * (1 - K), d, x + b, d);
    ctx.lineTo(r - b, d);
    ctx.bezierCurveTo(r - b * (1 - K), d, r, d - b * (1 - K), r, d - b);
    ctx.lineTo(r, y + e);
    ctx.bezierCurveTo(r, y + e * (1 - K), r + e * (1 - K), y, r + e, y);
    ctx.closePath();
  },
  fill() {
    if (!radial) return ctx.fill();
    // The path is fixed already; only the gradient is stretched.
    const [cx, cy, rx, ry] = radial;
    ctx.transform(Math.max(rx, 0.01), 0, 0, Math.max(ry, 0.01), cx, cy);
    ctx.fill();
    place();
  },
  stroke(w: number) { ctx.lineWidth = w; ctx.stroke(); },
  clip(x: number, y: number, w: number, h: number, snap: number) {
    ctx.save();
    if (snap) {
      const at = (v: number, o: number) => Math.round((v * user[0] + o) * scale);
      const [l, t, r, b] = [at(x, user[1]), at(y, user[2]), at(x + w, user[1]), at(y + h, user[2])];
      ctx.setTransform(1, 0, 0, 1, ox, 0);
      ctx.beginPath();
      ctx.rect(l, t, r - l, b - t);
      place();
    } else {
      ctx.beginPath();
      ctx.rect(x, y, w, h);
    }
    ctx.clip();
  },
  unclip() { ctx.restore(); font = -1; place(); },
  layer(opacity: number) {
    const { width, height } = ctx.canvas;
    layers.push({ ctx, opacity });
    const c = spare.pop() ?? Object.assign(document.createElement('canvas'), { width: 0 }).getContext('2d')!;
    if (c.canvas.width !== width || c.canvas.height !== height) Object.assign(c.canvas, { width, height });
    c.setTransform(1, 0, 0, 1, 0, 0);
    c.clearRect(0, 0, width, height);
    ctx = c;
    setup(c);
    font = -1;
    place();
  },
  unlayer() {
    const l = layers.pop();
    if (!l) return;
    const top = ctx;
    ctx = l.ctx;
    font = -1;
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.globalAlpha = l.opacity;
    ctx.drawImage(top.canvas, 0, 0);
    ctx.globalAlpha = 1;
    place();
    spare.push(top);
  },
  transform(s: number, dx: number, dy: number) { user = [s, dx, dy]; place(); },
  text(p: number, n: number, x: number, y: number, w: number, h: number, f: number, align: number) {
    const { up, down } = use(f);
    const s = trim(str(p, n), f, w);
    ctx.textAlign = align === 1 ? 'center' : align === 2 ? 'right' : 'left';
    ctx.fillText(s, x + (align * w) / 2, y + h / 2 + (up - down) / 2);
  },
  measure(p: number, n: number, f: number) { use(f); return ctx.measureText(str(p, n)).width; },
  bitmap(w: number, h: number, p: number) {
    const c = document.createElement('canvas');
    Object.assign(c, { width: w, height: h });
    const img = new ImageData(w, h);
    // BGRA to RGBA, a whole pixel at a time.
    const from = new Uint32Array(mem.buffer.slice(p, p + w * h * 4)), to = new Uint32Array(img.data.buffer);
    for (let i = 0; i < from.length; i++) { const v = from[i]; to[i] = (v & 0xff00ff00) | ((v >> 16) & 255) | ((v & 255) << 16); }
    c.getContext('2d')!.putImageData(img, 0, 0);
    pictures.set(nextPicture, c);
    return nextPicture++;
  },
  drop_bitmap(id: number) { pictures.delete(id); },
  draw_bitmap(id: number, x: number, y: number, w: number, h: number, r: number, opacity: number) {
    const c = pictures.get(id);
    if (!c || w <= 0 || h <= 0) return;
    // Cover the box, cropping whatever sticks out.
    const k = Math.min(c.width / w, c.height / h), sw = w * k, sh = h * k;
    ctx.save();
    ctx.globalAlpha = opacity;
    ctx.beginPath();
    ctx.roundRect(x, y, w, h, Math.max(0, Math.min(r, w / 2, h / 2)));
    ctx.clip();
    ctx.drawImage(c, (c.width - sw) / 2, (c.height - sh) / 2, sw, sh, x, y, w, h);
    ctx.restore();
    font = -1;
  },
  local_time(p: number) {
    const d = new Date();
    new Uint16Array(mem.buffer, p, 8).set([d.getFullYear(), d.getMonth() + 1, d.getDay(), d.getDate(), d.getHours(), d.getMinutes(), d.getSeconds(), d.getMilliseconds()]);
  },
};

const BADF = 8, NOENT = 44;
const wasi: Record<string, (...a: any[]) => number> = {
  clock_time_get(id: number, _p: bigint, out: number) {
    const ms = id === 0 ? Date.now() : performance.now() + 3_600_000;
    new DataView(mem.buffer).setBigUint64(out, BigInt(Math.round(ms * 1e6)), true);
    return 0;
  },
  random_get(p: number, n: number) { crypto.getRandomValues(new Uint8Array(mem.buffer, p, n)); return 0; },
  environ_sizes_get(a: number, b: number) { const v = new DataView(mem.buffer); v.setUint32(a, 0, true); v.setUint32(b, 0, true); return 0; },
  environ_get: () => 0,
  proc_exit() { throw new Error('The island stopped'); },
  fd_write(_fd: number, iov: number, n: number, out: number) {
    const v = new DataView(mem.buffer);
    let len = 0, msg = '';
    for (let i = 0; i < n; i++) { const [p, l] = [v.getUint32(iov + i * 8, true), v.getUint32(iov + i * 8 + 4, true)]; msg += str(p, l); len += l; }
    console.warn(msg);
    v.setUint32(out, len, true);
    return 0;
  },
};

export interface Engine {
  memory: WebAssembly.Memory;
  create(scene: number): number;
  buffer(): number;
  tick(i: number): number;
  draw(i: number): void;
  flags(i: number): number;
  bound(i: number, n: number): number;
  pointer(i: number, kind: number, x: number, y: number): void;
  wheel(i: number, up: number): number;
  key(i: number, k: number): void;
  type_text(i: number, len: number): void;
  ask(i: number, len: number): void;
  alert(i: number, n: number): void;
  hold_tab(i: number, n: number): void;
  moment(i: number, n: number): void;
  slot(i: number, place: number, k: number): void;
  style(i: number, k: number): void;
  show_home(i: number, on: number): void;
  tab(i: number): number;
  label(i: number): number;
  typed(i: number): number;
  fonts_ready(i: number): void;
  reduced_motion(on: number): void;
  light(on: number): void;
}

async function start(): Promise<Engine> {
  ctx = document.createElement('canvas').getContext('2d')!;
  setup(ctx);
  const files = Object.fromEntries(['fd_close', 'fd_fdstat_get', 'fd_filestat_get', 'fd_prestat_get', 'fd_prestat_dir_name', 'fd_read'].map((n) => [n, () => BADF]));
  const paths = Object.fromEntries(['path_create_directory', 'path_filestat_get', 'path_open', 'path_rename'].map((n) => [n, () => NOENT]));
  const host = { canvas, wasi_snapshot_preview1: { ...files, ...paths, ...wasi } } as unknown as WebAssembly.Imports;
  const res = await fetch(url);
  const { instance } = res.headers.get('content-type')?.startsWith('application/wasm')
    ? await WebAssembly.instantiateStreaming(res, host)
    : await WebAssembly.instantiate(await res.arrayBuffer(), host);
  const x = instance.exports as unknown as Engine & { _initialize(): void };
  mem = x.memory;
  x._initialize();
  return x;
}

let engine: Promise<Engine> | undefined;
export const load = () => (engine ??= start());

/** Draws island `i` on `to`; `s` device pixels per app unit, `left` where the app's x = 0 goes. */
export function paint(x: Engine, i: number, to: Ctx, s: number, left: number) {
  ctx = to;
  font = -1;
  [scale, ox, user] = [s, left, [1, 0, 0]];
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.clearRect(0, 0, ctx.canvas.width, ctx.canvas.height);
  setup(ctx);
  place();
  x.draw(i);
}
