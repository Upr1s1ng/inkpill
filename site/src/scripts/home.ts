import { calm, fit, isle, peek, restMusic, startTimer, volumePeek } from './island';
import { answer } from './command';
import { LINE_STEPS, pause, pick, play, player, position, setSound, setVolume } from './player';
import { songs, words, type Line } from './songs';

const $ = <T extends Element = HTMLElement>(s: string) => document.querySelector<T>(s)!;
const $$ = <T extends Element = HTMLElement>(s: string) => [...document.querySelectorAll<T>(s)];

// ---- The song: island, records and the big lyrics follow one clock
const COLORS: Record<string, string> = { night: '#ff86a8', boat: '#6cc6ff', toast: '#ffc21a' };
const ticker = $('#ly');
const verse = $('#verse');
const recs = $$<HTMLButtonElement>('.rec');

const fill = (el: Element, l: Line) => {
  el.replaceChildren(
    ...words(l).flatMap((w, i) => {
      const word = document.createElement('span');
      word.className = 'w';
      word.append(...w.map((s) => Object.assign(document.createElement('i'), { textContent: s })));
      return i ? [' ', word] : [word];
    }),
  );
};
const light = (el: Element, l: Line, at: number) => {
  const s = el.querySelectorAll('i');
  l.at.forEach((n, i) => s[i].classList.toggle('on', n <= at));
};

let line = -1;
function dress() {
  const s = player.song;
  for (const u of $$('[data-art]')) u.setAttribute('href', `#sl-${s.id}`);
  for (const e of $$('[data-title]')) e.textContent = s.title;
  for (const e of $$('[data-artist]')) e.textContent = s.artist;
  document.documentElement.style.setProperty('--c', COLORS[s.id]);
  $('meta[name=theme-color]').setAttribute('content', COLORS[s.id]);
  s.lines.forEach((l, i) => fill(verse.children[i].firstElementChild!, l));
  line = -1;
}
function state() {
  document.documentElement.classList.toggle('playing', player.playing);
  $('#pp').setAttribute('aria-label', player.playing ? 'Pause' : 'Play');
  for (const r of recs) r.setAttribute('aria-pressed', String(r.dataset.song === player.song.id));
  for (const b of $$('[data-sound]')) {
    b.setAttribute('aria-pressed', String(player.sound));
    b.textContent = b.classList.contains('snd') ? (player.sound ? 'Sound on' : 'Sound off') : player.sound ? 'Turn the sound off' : 'Turn the sound on';
  }
}
function draw() {
  const p = position();
  const n = Math.floor(p / LINE_STEPS);
  const l = player.song.lines[n];
  if (n !== line) {
    line = n;
    fill(ticker, l);
    [...verse.children].forEach((e, i) => {
      e.classList.toggle('now', i === n);
      if (i !== n) light(e, player.song.lines[i], i < n ? 99 : -1);
    });
    fit();
  }
  light(ticker, l, p % LINE_STEPS);
  light(verse.children[n], l, p % LINE_STEPS);
  $('#seek').style.setProperty('--p', String((p / 64) * 100));
}
function choose(i: number, sound = player.sound) {
  if (sound) setSound(true);
  pick(songs[(i + songs.length) % songs.length]);
  dress();
  play(0);
  state();
  restMusic();
  draw();
}
const index = () => songs.indexOf(player.song);

recs.forEach((r, i) => r.addEventListener('click', () => {
  if (player.song === songs[i] && player.playing && player.sound) { pause(); state(); } else if (player.song === songs[i] && !player.playing) { setSound(true); play(); state(); } else choose(i, true);
}));
$('#prev').addEventListener('click', () => choose(index() - 1));
$('#nxt').addEventListener('click', () => choose(index() + 1));
$('#pp').addEventListener('click', () => {
  if (player.playing) pause();
  else { setSound(true); play(); }
  state();
});
for (const b of $$('[data-sound]')) b.addEventListener('click', () => {
  setSound(!player.sound);
  if (player.sound && !player.playing) play();
  state();
});
[...verse.children].forEach((e, i) => e.addEventListener('click', () => {
  play(i * LINE_STEPS);
  state();
  draw();
}));

const vol = $<HTMLInputElement>('#vol');
const volume = (v: number) => {
  setVolume(v);
  vol.value = String(player.volume);
  vol.style.setProperty('--p', String(player.volume));
  volumePeek(player.volume);
};
vol.addEventListener('input', () => volume(vol.valueAsNumber));
isle.addEventListener('wheel', (e) => {
  e.preventDefault();
  volume(player.volume - Math.sign(e.deltaY) * 4);
}, { passive: false });

dress();
if (!calm.matches) play(0);
state();
restMusic();
draw();
setInterval(() => player.playing && !document.hidden && draw(), 40);

// ---- Command bar
const q = $<HTMLInputElement>('#cmd');
const res = $('#cmd-out');
let ans = answer(q.value);
const showAnswer = () => {
  ans = answer(q.value);
  res.hidden = !ans;
  if (!ans) return;
  res.querySelector('b')!.textContent = ans.out;
  res.querySelector('span')!.textContent = ans.note;
  const sw = res.querySelector<HTMLElement>('i')!;
  sw.hidden = !ans.swatch;
  sw.style.background = ans.swatch ?? '';
};
q.addEventListener('input', showAnswer);
q.closest('form')!.addEventListener('submit', async (e) => {
  e.preventDefault();
  if (!ans) return;
  if (ans.timer) {
    startTimer(...ans.timer);
    q.value = '';
    showAnswer();
  } else if (ans.copy) {
    try {
      await navigator.clipboard.writeText(ans.out);
      peek('Copied', ans.out, '#ffc21a');
    } catch {
      peek('Copy failed', '', '#ff5a36');
    }
  }
});
showAnswer();
let typing = 0;
for (const b of $$('[data-type]')) b.addEventListener('click', () => {
  const t = b.dataset.type!;
  clearInterval(typing);
  let n = calm.matches ? t.length : 0;
  const put = () => {
    q.value = t.slice(0, n);
    showAnswer();
    if (n++ >= t.length) clearInterval(typing);
  };
  put();
  typing = window.setInterval(put, 38);
});

// ---- Alerts
for (const b of $$('[data-peek]')) b.addEventListener('click', () => peek(b.dataset.peek!, b.dataset.sub, b.dataset.c));

// ---- Water
const sea = $('#tide');
let ml = 750;
const pour = (by: number) => {
  ml = Math.min(2500, ml + by);
  sea.style.setProperty('--ml', String(ml / 2500));
  $('#ml').textContent = `${(ml / 1000).toLocaleString('en-US', { maximumFractionDigits: 2 })} of 2.5 litres`;
};
for (const b of $$('[data-ml]')) b.addEventListener('click', () => {
  const full = ml >= 2500;
  if (full) ml = 0;
  pour(full ? 0 : Number(b.dataset.ml));
  if (ml === 2500) peek('That’s the day done', '2.5 litres', '#6cc6ff');
});

// ---- Tour
const names = $$('[data-tab]');
for (const b of names) {
  const go = () => {
    for (const o of names) o.setAttribute('aria-pressed', String(o === b));
    for (const s of $$('[data-pane]')) s.hidden = s.dataset.pane !== b.dataset.tab;
  };
  b.addEventListener('click', go);
}
