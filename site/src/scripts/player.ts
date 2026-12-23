// A tiny synthesiser. Nothing is downloaded: every note is made in the browser when it is played.
import { songs, type Song } from './songs';

export const LINE_STEPS = 16;
const STEPS = 64;
const hz = (m: number) => 440 * 2 ** ((m - 69) / 12);

export const player = { song: songs[0], playing: false, sound: false, volume: 70 };

let ctx: AudioContext | undefined;
let out: GainNode;
let echo: GainNode;
let noise: AudioBuffer;
let bus: GainNode | undefined;
let base = 0; // clock time at which position 0 was
let held = 0; // position while paused
let next = 0;
let pump = 0;

const eighth = () => 30 / player.song.bpm;
const clock = () => (player.sound && ctx ? ctx.currentTime : performance.now() / 1000);
/** Position in eighth notes, looping over the song's four lines. */
export const position = () => {
  const s = player.playing ? (clock() - base) / eighth() : held;
  return ((s % STEPS) + STEPS) % STEPS;
};

function wire() {
  ctx = new AudioContext();
  noise = ctx.createBuffer(1, ctx.sampleRate, ctx.sampleRate);
  const d = noise.getChannelData(0);
  for (let i = 0; i < d.length; i++) d[i] = Math.random() * 2 - 1;
  out = ctx.createGain();
  const squash = ctx.createDynamicsCompressor();
  out.connect(squash).connect(ctx.destination);
}

/** Each run gets its own bus, so stopping cuts every note already queued. */
function freshBus(c: AudioContext) {
  bus?.gain.setTargetAtTime(0, c.currentTime, 0.02);
  bus = c.createGain();
  bus.connect(out);
  echo = c.createGain();
  echo.gain.value = 0.28;
  const delay = c.createDelay(1);
  delay.delayTime.value = eighth() * 1.5;
  const back = c.createGain();
  back.gain.value = 0.3;
  echo.connect(delay).connect(bus);
  delay.connect(back).connect(delay);
}

interface Voice { type: OscillatorType; m: number; t: number; len: number; vol: number; cut: number; wet?: boolean; attack?: number }
function voice(c: AudioContext, v: Voice) {
  const o = c.createOscillator();
  const f = c.createBiquadFilter();
  const g = c.createGain();
  o.type = v.type;
  o.frequency.value = hz(v.m);
  f.frequency.value = v.cut;
  const a = v.attack ?? 0.012;
  g.gain.setValueAtTime(0, v.t);
  g.gain.linearRampToValueAtTime(v.vol, v.t + a);
  g.gain.setTargetAtTime(0, v.t + Math.max(a, v.len * 0.6), v.len * 0.25);
  o.connect(f).connect(g).connect(bus!);
  if (v.wet) g.connect(echo);
  o.start(v.t);
  o.stop(v.t + v.len * 2 + 0.2);
}
function hit(c: AudioContext, t: number, len: number, vol: number, type: BiquadFilterType, freq: number) {
  const s = c.createBufferSource();
  const f = c.createBiquadFilter();
  const g = c.createGain();
  s.buffer = noise;
  f.type = type;
  f.frequency.value = freq;
  g.gain.setValueAtTime(vol, t);
  g.gain.exponentialRampToValueAtTime(0.001, t + len);
  s.connect(f).connect(g).connect(bus!);
  s.start(t, Math.random() * 0.5);
  s.stop(t + len);
}
function kick(c: AudioContext, t: number, vol: number) {
  const o = c.createOscillator();
  const g = c.createGain();
  o.frequency.setValueAtTime(130, t);
  o.frequency.exponentialRampToValueAtTime(44, t + 0.11);
  g.gain.setValueAtTime(vol, t);
  g.gain.exponentialRampToValueAtTime(0.001, t + 0.28);
  o.connect(g).connect(bus!);
  o.start(t);
  o.stop(t + 0.3);
}

function step(c: AudioContext, song: Song, n: number, t: number) {
  const e = eighth();
  const chord = song.chords[Math.floor(n / 8) % 8];
  const beat = n % 8;
  const line = song.lines[Math.floor(n / LINE_STEPS)];
  const k = line.at.indexOf(n % LINE_STEPS);
  if (k >= 0) {
    const len = ((line.at[k + 1] ?? line.at[k] + 3) - line.at[k]) * e;
    voice(c, { type: 'triangle', m: line.notes[k], t, len: len * 0.95, vol: 0.3, cut: 2600, wet: true });
    if (song.id === 'night') voice(c, { type: 'sawtooth', m: line.notes[k], t, len: len * 0.9, vol: 0.06, cut: 1700, wet: true });
  }
  if (song.id === 'night') {
    if (!beat) for (const m of chord) { voice(c, { type: 'sawtooth', m, t, len: e * 7, vol: 0.05, cut: 850, attack: 0.25 }); voice(c, { type: 'sawtooth', m: m + 0.09, t, len: e * 7, vol: 0.05, cut: 850, attack: 0.25 }); }
    voice(c, { type: 'sawtooth', m: chord[0] - (chord[0] > 54 ? 24 : 12), t, len: e * 0.7, vol: 0.2, cut: 320 });
    if (beat % 4 === 0) kick(c, t, 0.55);
    if (beat % 4 === 2) hit(c, t, 0.16, 0.16, 'bandpass', 1900);
    hit(c, t, 0.04, 0.05, 'highpass', 8000);
  } else if (song.id === 'boat') {
    if (!beat) {
      for (const m of chord) voice(c, { type: 'triangle', m, t, len: e * 7.5, vol: 0.09, cut: 1200, attack: 0.5 });
      hit(c, t, e * 7, 0.045, 'lowpass', 700);
    }
    if (beat % 4 === 0) voice(c, { type: 'sine', m: chord[beat ? 1 : 0] - 12, t, len: e * 3, vol: 0.28, cut: 500 });
    if (beat % 2) voice(c, { type: 'sine', m: chord[(beat >> 1) % 3] + 12, t, len: e * 1.5, vol: 0.07, cut: 3000, wet: true });
  } else {
    if (beat % 2) for (const m of chord) voice(c, { type: 'triangle', m: m + 12, t, len: e * 0.4, vol: 0.09, cut: 2400 });
    if (beat % 2 === 0) voice(c, { type: 'triangle', m: chord[beat % 4 ? 1 : 0] - 12, t, len: e * 0.9, vol: 0.32, cut: 600 });
    if (beat % 4 === 0) kick(c, t, 0.45);
    if (beat % 4 === 2) hit(c, t, 0.09, 0.14, 'bandpass', 2600);
    if (beat % 2) hit(c, t, 0.035, 0.06, 'highpass', 7000);
  }
}

function queue() {
  if (!ctx || !player.sound || !player.playing) return;
  const ahead = ctx.currentTime + (document.hidden ? 1.6 : 0.25);
  for (let t = base + next * eighth(); t < ahead; t = base + ++next * eighth()) {
    if (t >= ctx.currentTime - 0.01) step(ctx, player.song, next % STEPS, Math.max(t, ctx.currentTime));
  }
}

function begin(pos: number) {
  if (player.sound) {
    if (!ctx) wire();
    ctx!.resume();
    freshBus(ctx!);
    setVolume(player.volume);
  } else if (ctx) bus?.gain.setTargetAtTime(0, ctx.currentTime, 0.02);
  base = clock() + (player.sound ? 0.05 : 0) - pos * eighth();
  next = Math.ceil(pos);
  clearInterval(pump);
  if (player.sound) {
    queue();
    pump = window.setInterval(queue, 60);
  }
}

export function setVolume(v: number) {
  player.volume = Math.max(0, Math.min(100, Math.round(v)));
  if (ctx) out.gain.setTargetAtTime((player.volume / 100) ** 2 * 0.9, ctx.currentTime, 0.015);
}
export function play(from = held) {
  player.playing = true;
  begin(from);
}
export function pause() {
  held = position();
  player.playing = false;
  clearInterval(pump);
  if (ctx) bus?.gain.setTargetAtTime(0, ctx.currentTime, 0.02);
}
export function setSound(on: boolean) {
  const pos = position();
  player.sound = on;
  if (player.playing) begin(pos);
}
export function pick(song: Song) {
  held = 0;
  player.song = song;
  if (player.playing) begin(0);
}
