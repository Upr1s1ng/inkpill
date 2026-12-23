// A small part of the app's command bar (src/modules/command.rs), enough to try it in a page.
export interface Answer { out: string; note: string; copy?: boolean; timer?: [number, string]; swatch?: string }

const UNITS: Record<string, [string, number]> = {
  mm: ['len', 0.001], cm: ['len', 0.01], m: ['len', 1], km: ['len', 1000], in: ['len', 0.0254], inch: ['len', 0.0254], ft: ['len', 0.3048], yd: ['len', 0.9144], mi: ['len', 1609.344], miles: ['len', 1609.344],
  g: ['mass', 1], kg: ['mass', 1000], oz: ['mass', 28.349523125], lb: ['mass', 453.59237], lbs: ['mass', 453.59237],
  ml: ['vol', 0.001], l: ['vol', 1], cup: ['vol', 0.2365882365], cups: ['vol', 0.2365882365], gal: ['vol', 3.785411784],
  kb: ['data', 1], mb: ['data', 1024], gb: ['data', 1024 ** 2], tb: ['data', 1024 ** 3],
  kmh: ['speed', 1], mph: ['speed', 1.609344],
  c: ['temp', 0], f: ['temp', 0], k: ['temp', 0],
};
const show = (n: number) => n.toLocaleString('en-US', { maximumFractionDigits: Math.abs(n) >= 100 ? 2 : 4 });

/** Plain recursive descent: + - * / % ^, brackets, sqrt and "15% of 80". Returns null if it is not maths. */
export function maths(src: string): number | null {
  const s = src.toLowerCase().replace(/\s+/g, '').replace(/×/g, '*').replace(/÷/g, '/').replace(/%of/g, '%*').replace(/(\d),(?=\d{3}\b)/g, '$1');
  let i = 0;
  const fail = () => { throw 0; };
  const atom = (): number => {
    if (s[i] === '-') { i++; return -power(); }
    if (s.startsWith('sqrt', i)) { i += 4; return Math.sqrt(atom()); }
    if (s[i] === '(') { i++; const v = sum(); if (s[i++] !== ')') fail(); return v; }
    const m = /^\d*\.?\d+|^\d+\./.exec(s.slice(i));
    if (!m) return fail() as never;
    i += m[0].length;
    return Number(m[0]);
  };
  const power = (): number => {
    let v = atom();
    if (s[i] === '%' ) { i++; v /= 100; }
    if (s[i] === '^') { i++; v **= power(); }
    return v;
  };
  const product = (): number => {
    let v = power();
    for (;;) {
      if (s[i] === '*') { i++; v *= power(); } else if (s[i] === '/') { i++; v /= power(); } else return v;
    }
  };
  const sum = (): number => {
    let v = product();
    for (;;) {
      if (s[i] === '+') { i++; v += product(); } else if (s[i] === '-') { i++; v -= product(); } else return v;
    }
  };
  try {
    const v = sum();
    return i === s.length && Number.isFinite(v) ? v : null;
  } catch {
    return null;
  }
}

function convert(n: number, a: string, b: string): number | null {
  const x = UNITS[a], y = UNITS[b];
  if (!x || !y || x[0] !== y[0]) return null;
  if (x[0] !== 'temp') return (n * x[1]) / y[1];
  const c = a === 'f' ? ((n - 32) * 5) / 9 : a === 'k' ? n - 273.15 : n;
  return b === 'f' ? (c * 9) / 5 + 32 : b === 'k' ? c + 273.15 : c;
}

export function answer(input: string): Answer | null {
  const q = input.trim();
  const l = q.toLowerCase();
  if (!q) return null;
  let m = /^(?:t|timer)\s+(?:(\d{1,2})\s*h)?\s*(?:(\d{1,3})\s*m(?:in)?)?\s*(?:(\d{1,3})\s*s)?(?:\s+(.+))?$/.exec(l);
  if (m && (m[1] || m[2] || m[3])) {
    const sec = Number(m[1] ?? 0) * 3600 + Number(m[2] ?? 0) * 60 + Number(m[3] ?? 0);
    const label = m[4] ? m[4][0].toUpperCase() + m[4].slice(1, 24) : 'Timer';
    if (sec) return { out: `${label}, ${clockText(sec)}`, note: 'Enter to start', timer: [sec, label] };
  }
  m = /^(-?[\d.]+)\s*([a-z]+)\s+(?:to|in)\s+([a-z]+)$/.exec(l);
  if (m) {
    const v = convert(Number(m[1]), m[2], m[3]);
    if (v !== null) return { out: `${show(v)} ${m[3]}`, note: 'Enter to copy', copy: true };
  }
  m = /^(\d{1,15})\s+to\s+(hex|bin|oct)$/.exec(l);
  if (m) return { out: { hex: '0x', bin: '0b', oct: '0o' }[m[2]]! + Number(m[1]).toString({ hex: 16, bin: 2, oct: 8 }[m[2]]), note: 'Enter to copy', copy: true };
  m = /^(?:color|colour)?\s*#([0-9a-f]{6})$/.exec(l);
  if (m) return { out: `rgb(${[0, 2, 4].map((i) => parseInt(m![1].slice(i, i + 2), 16)).join(', ')})`, note: 'Enter to copy', copy: true, swatch: `#${m[1]}` };
  if (l === 'flip') return { out: Math.random() < 0.5 ? 'Heads' : 'Tails', note: 'Enter to copy', copy: true };
  m = /^roll\s+(\d{0,2})d(\d{1,3})$/.exec(l);
  if (m && Number(m[2]) > 0) {
    const r = Array.from({ length: Math.max(1, Number(m[1] || 1)) }, () => 1 + Math.floor(Math.random() * Number(m![2])));
    return { out: r.length > 1 && r.length < 7 ? `${r.join(' + ')} = ${r.reduce((a, b) => a + b)}` : String(r.reduce((a, b) => a + b)), note: 'Enter to copy', copy: true };
  }
  m = /^days until (\d{4}-\d{2}-\d{2})$/.exec(l);
  if (m && !Number.isNaN(Date.parse(m[1]))) {
    const now = new Date();
    const d = Math.round((Date.parse(m[1]) - Date.UTC(now.getFullYear(), now.getMonth(), now.getDate())) / 864e5);
    return { out: `${show(d)} days`, note: 'Enter to copy', copy: true };
  }
  if (/\d/.test(l)) {
    const v = maths(l);
    if (v !== null) return { out: show(v), note: 'Enter to copy', copy: true };
  }
  if (/^(weather|win|open|snip|pick|tr|sp|queue|play|device|join|next|agenda|set|lock|sleep|battery|sw)\b/.test(l) || /^[£$€¥]?\d[\d.]*\s*[a-z]{0,3}\s+(to|in)\s+[a-z]{3}$/.test(l)) return { out: 'That one needs the app', note: 'It works there' };
  return { out: `Search the web for “${q}”`, note: 'In the app' };
}

export const clockText = (sec: number) => {
  const h = Math.floor(sec / 3600), m = Math.floor((sec % 3600) / 60), s = String(sec % 60).padStart(2, '0');
  return h ? `${h}:${String(m).padStart(2, '0')}:${s}` : `${m}:${s}`;
};
