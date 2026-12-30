// Moves the painted sea: slow swell on the water, drifting cloud, a breathing lamp, and rings where
// the pointer touches the water. Drawn over the still pictures, which stay whenever this can't run.
const VERT = 'attribute vec2 a; void main() { gl_Position = vec4(a, 0., 1.); }';
const FRAG = `precision highp float;
uniform sampler2D day, night;
uniform vec4 box;      // the picture on the canvas: left, top, width, height
uniform vec2 size, lamp;
uniform float t, dark, sea, aspect;
uniform vec3 rings[6]; // where in the picture, and how long ago
float hash(vec2 p) { p = fract(p * vec2(.1031, .1130)); p += dot(p, p.yx + 33.33); return fract((p.x + p.y) * p.x * 7.31); }
float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f);
  return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + 1.), f.x), f.y) - .5;
}
// The water as a flat plane seen from just above it.
vec2 plane(vec2 uv) { return vec2((uv.x - .5) * aspect, .5) / (max(uv.y - sea, 0.) + .03); }
void main() {
  vec2 uv = (vec2(gl_FragCoord.x, size.y - gl_FragCoord.y) - box.xy) / box.zw, o = vec2(0);
  float d = uv.y - sea, shine = 0.;
  if (d > 0.) {
    vec2 w = plane(uv);
    float near = smoothstep(0., .06, d);
    float a = noise(vec2(w.x * 1.1 + t * .10, w.y * 5. + t * .42));
    float b = noise(vec2(w.x * 2.3 - t * .16, w.y * 11. - t * .6) + 7.);
    o = vec2(a + b * .7, a * .5 + b * .5) * near * vec2(.007 + .03 * d, .003 + .02 * d);
    shine = (a + b) * near * mix(.055, .035, dark);
    for (int i = 0; i < 6; i++) {
      float age = rings[i].z;
      if (age < 0. || age > 4.) continue;
      vec2 v = w - plane(rings[i].xy);
      float r = length(v), e = r - age * .75;
      float k = sin(e * 17.) * exp(-e * e * 14.) * exp(-age * 1.1) * smoothstep(0., .15, age) * near;
      o += v / max(r, .001) * vec2(1, .5) * k * d * .05;
      shine += k * mix(.10, .075, dark);
    }
  } else {
    float up = smoothstep(.12, .42, -d);
    o.x = (noise(vec2(uv.x * 2.2 + t * .022, uv.y * 7.)) + .5 * noise(vec2(uv.x * 4. - t * .03, uv.y * 13.))) * .05 * up;
  }
  vec2 q = uv + o;
  if (d > 0.) q.y = max(q.y, sea + min(d, .002));
  vec3 c = mix(texture2D(day, q).rgb, texture2D(night, q).rgb, dark);
  // Low sun while one turns into the other.
  float dusk = 4. * dark * (1. - dark);
  c += vec3(.30, .11, .0) * dusk * exp(-pow(d / (d > 0. ? .10 : .17), 2.)) * smoothstep(.12, .55, dot(c, vec3(.33)));
  vec2 l = (uv - lamp) * vec2(aspect, 1.);
  c += vec3(1., .62, .28) * exp(-dot(l, l) * 900.) * smoothstep(.55, 1., dark) * (.10 + .10 * noise(vec2(t * .9, 3.)) + .05 * sin(t * .8));
  c += shine * (.35 + dot(c, vec3(.4)));
  gl_FragColor = vec4(c + (hash(gl_FragCoord.xy) - .5) / 200., 1.);
}`;

import { idle } from './idle';

const calm = matchMedia('(prefers-reduced-motion: reduce)');

export class Water {
  private canvas = document.createElement('canvas');
  private gl: WebGLRenderingContext | null = null;
  private at: Record<string, WebGLUniformLocation | null> = {};
  private tex: (WebGLTexture | null)[] = [null, null];
  private from: string[] = ['', ''];
  private asked: string[] = ['', ''];
  private stale = true;
  private measured?: HTMLImageElement;
  private rings: { x: number; y: number; t: number }[] = [];
  private last = [0, 0];
  private seen = false;
  private raf = 0;
  private drawn = 0;
  private box = [0, 0, 1, 1];

  /** `pictures` are the day and night images; `dark` says how far into the night it is, 0 to 1. */
  constructor(private host: HTMLElement, private pictures: HTMLImageElement[], private dark: () => number) {
    this.canvas.className = 'water';
    this.canvas.setAttribute('aria-hidden', 'true');
    // The still picture is there already, so this can wait for a quiet moment close to being seen.
    const near = new IntersectionObserver(([e]) => { if (e.isIntersecting) { near.disconnect(); idle(() => this.start()); } }, { rootMargin: '60%' });
    near.observe(host);
  }

  private async start() {
    const { host, pictures } = this;
    const gl = this.canvas.getContext('webgl', { alpha: false, antialias: false, depth: false, powerPreference: 'low-power' });
    if (!gl || !(await this.build(gl))) return;
    this.gl = gl;
    this.canvas.hidden = true;
    pictures[1].closest('picture')!.after(this.canvas);
    this.canvas.addEventListener('webglcontextlost', () => { this.gl = null; this.canvas.remove(); });
    pictures.forEach((p) => p.addEventListener('load', () => { this.stale = true; this.wake(); }));
    new ResizeObserver(() => { this.stale = true; this.wake(); }).observe(host);
    new IntersectionObserver(([e]) => { this.seen = e.isIntersecting; this.wake(); }).observe(host);
    document.addEventListener('visibilitychange', () => this.wake());
    calm.addEventListener('change', () => this.wake());
    const touch = (e: PointerEvent) => this.ring(e.clientX, e.clientY, e.type === 'pointerdown');
    host.addEventListener('pointermove', touch, { passive: true });
    host.addEventListener('pointerdown', touch, { passive: true });
  }

  private async build(gl: WebGLRenderingContext) {
    const program = gl.createProgram()!;
    for (const [kind, code] of [[gl.VERTEX_SHADER, VERT], [gl.FRAGMENT_SHADER, FRAG]] as const) {
      const s = gl.createShader(kind)!;
      gl.shaderSource(s, code);
      gl.compileShader(s);
      gl.attachShader(program, s);
    }
    gl.linkProgram(program);
    // Asking for the result any earlier would hold up the page until the driver is done.
    const done = gl.getExtension('KHR_parallel_shader_compile');
    while (done && !gl.isContextLost() && !gl.getProgramParameter(program, done.COMPLETION_STATUS_KHR)) await new Promise((r) => setTimeout(r, 30));
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return false;
    gl.useProgram(program);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const a = gl.getAttribLocation(program, 'a');
    gl.enableVertexAttribArray(a);
    gl.vertexAttribPointer(a, 2, gl.FLOAT, false, 0, 0);
    for (const n of ['day', 'night', 'box', 'size', 'lamp', 't', 'dark', 'sea', 'aspect', 'rings']) this.at[n] = gl.getUniformLocation(program, n);
    gl.uniform1i(this.at.day, 0);
    gl.uniform1i(this.at.night, 1);
    return true;
  }

  /** Whether picture `n` is on the graphics card. Unpacks it in the background if it isn't. */
  private ready(n: number) {
    const p = this.pictures[n], src = p.currentSrc;
    if (!p.complete || !p.naturalWidth) return false;
    if (this.asked[n] !== src) {
      this.asked[n] = src;
      // From the file (it is in the cache): unpacking the element itself would hold up the page.
      fetch(src).then((r) => r.blob()).then((b) => createImageBitmap(b)).then((b) => { if (this.gl && this.asked[n] === src) this.upload(n, b, src); b.close(); this.wake(); }, () => {});
    }
    return this.from[n] === src;
  }

  private upload(n: number, picture: ImageBitmap, src: string) {
    const gl = this.gl!;
    this.tex[n] ??= gl.createTexture();
    gl.activeTexture(gl.TEXTURE0 + n);
    gl.bindTexture(gl.TEXTURE_2D, this.tex[n]);
    for (const [k, v] of [[gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE], [gl.TEXTURE_MIN_FILTER, gl.LINEAR]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, picture);
    this.from[n] = src;
    this.stale = true;
  }

  private ring(cx: number, cy: number, now: boolean) {
    const r = this.host.getBoundingClientRect(), [l, t, w, h] = this.box;
    const x = (cx - r.left - l) / w, y = (cy - r.top - t) / h;
    if (!now && Math.hypot(cx - this.last[0], cy - this.last[1]) < 70) return;
    this.last = [cx, cy];
    if (calm.matches || y < this.sea + 0.015) return;
    this.rings = [{ x, y, t: performance.now() }, ...this.rings].slice(0, 6);
  }

  private get upright() { const p = this.pictures.find((p) => p.naturalWidth); return !!p && p.naturalHeight > p.naturalWidth; }
  /** Where the water begins in the picture (assets/sea.py). */
  private get sea() { return this.upright ? 0.4495 : 0.6355; }

  wake() {
    if (this.raf || !this.gl || !this.seen || document.hidden) return;
    this.raf = requestAnimationFrame((t) => this.frame(t));
  }

  private frame(t: number) {
    this.raf = 0;
    const gl = this.gl;
    if (!gl || !this.seen || document.hidden) return;
    if (calm.matches) { this.canvas.hidden = true; return; }
    this.wake();
    this.rings = this.rings.filter((r) => t - r.t < 4000);
    // The swell is slow: 30 frames a second is plenty until something touches it.
    if (!this.rings.length && t - this.drawn < 30) return;
    this.drawn = t;
    this.draw(t);
  }

  draw(t = performance.now()) {
    const gl = this.gl;
    if (!gl || calm.matches) return;
    const dark = this.dark();
    // The one that isn't on screen can still be on its way.
    const ok = [0, 1].map((n) => this.ready(n) || !(n ? dark > 0 : dark < 1)).every(Boolean);
    this.canvas.hidden = !ok;
    if (!ok) return;
    const p = this.pictures[dark < 1 ? 0 : 1];
    if ((this.stale || this.measured !== p) && !this.measure(gl, p)) return;
    gl.uniform1f(this.at.t, (t / 1000) % 4000);
    gl.uniform1f(this.at.dark, dark);
    gl.uniform3fv(this.at.rings, [0, 1, 2, 3, 4, 5].flatMap((i) => { const o = this.rings[i]; return o ? [o.x, o.y, Math.max(0, t - o.t) / 1000] : [0, 0, -1]; }));
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  /** Where everything is. Only changes with the size of the window or the picture. */
  private measure(gl: WebGLRenderingContext, p: HTMLImageElement) {
    const host = this.host.getBoundingClientRect(), r = p.getBoundingClientRect();
    if (!r.width || !host.width) return false;
    const s = Math.min(devicePixelRatio || 1, 1.5, 2200 / host.width);
    const w = Math.round(host.width * s), h = Math.round(host.height * s);
    if (this.canvas.width !== w || this.canvas.height !== h) Object.assign(this.canvas, { width: w, height: h });
    // As `object-fit: cover` lays it out.
    const fit = Math.max(r.width / p.naturalWidth, r.height / p.naturalHeight), [iw, ih] = [p.naturalWidth * fit, p.naturalHeight * fit];
    const [px, py] = getComputedStyle(p).objectPosition.split(' ').map((v) => parseFloat(v) / 100);
    this.box = [r.left - host.left + (r.width - iw) * px, r.top - host.top + (r.height - ih) * py, iw, ih];
    gl.viewport(0, 0, w, h);
    gl.uniform4f(this.at.box, ...(this.box.map((v) => v * s) as [number, number, number, number]));
    gl.uniform2f(this.at.size, w, h);
    gl.uniform2f(this.at.lamp, ...((this.upright ? [0.6487, 0.4209] : [0.7354, 0.5833]) as [number, number]));
    gl.uniform1f(this.at.sea, this.sea);
    gl.uniform1f(this.at.aspect, iw / ih);
    this.stale = false;
    this.measured = p;
    return true;
  }
}
