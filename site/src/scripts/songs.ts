// Three made-up songs. Each line is two bars; `|` splits a word into sung syllables.
// `at` is the eighth-note each syllable lands on, `notes` are MIDI numbers.
export interface Line { text: string; at: number[]; notes: number[] }
export interface Song { id: string; title: string; artist: string; bpm: number; chords: number[][]; lines: Line[] }

const Am = [57, 60, 64], F = [53, 57, 60], C = [60, 55, 64], G = [55, 59, 62];
const D = [57, 62, 66, 61], Bm = [54, 59, 62, 57], Gmaj = [55, 59, 62, 66], A = [57, 61, 64, 59];

export const songs: Song[] = [
  {
    id: 'night', title: 'Midnight City Lights', artist: 'The Wanderers', bpm: 100,
    chords: [Am, F, C, G, Am, F, C, G],
    lines: [
      { text: 'Dri|ving through the ci|ty at night', at: [0, 1, 2, 3, 4, 5, 6, 8], notes: [69, 69, 72, 71, 69, 67, 64, 69] },
      { text: 'All the win|dows glow|ing gold', at: [0, 1, 2, 3, 4, 6, 8], notes: [64, 67, 72, 72, 71, 72, 74] },
      { text: 'Eve|ry light’s a sto|ry wait|ing', at: [0, 1, 2, 4, 5, 6, 8, 10], notes: [72, 72, 76, 74, 72, 71, 69, 72] },
      { text: 'Eve|ry street a road we’ve known', at: [0, 1, 2, 4, 5, 6, 8], notes: [76, 76, 74, 72, 72, 74, 71] },
    ],
  },
  {
    id: 'boat', title: 'Slow Boat', artist: 'Paper Harbour', bpm: 84,
    chords: [D, Bm, Gmaj, A, D, Bm, Gmaj, A],
    lines: [
      { text: 'Take the slow boat, take your time', at: [0, 1, 2, 4, 6, 7, 8], notes: [66, 69, 71, 69, 66, 69, 71] },
      { text: 'No one’s wait|ing on the shore', at: [0, 1, 2, 4, 5, 6, 8], notes: [71, 71, 74, 71, 69, 71, 73] },
      { text: 'Let the light|house count the mi|nutes', at: [0, 1, 2, 3, 4, 6, 8, 10], notes: [69, 71, 74, 74, 71, 69, 66, 66] },
      { text: 'We don’t need them a|ny|more', at: [0, 1, 2, 4, 5, 6, 8], notes: [67, 71, 74, 71, 69, 67, 64] },
    ],
  },
  {
    id: 'toast', title: 'Second Breakfast', artist: 'The Good Neighbours', bpm: 116,
    chords: [C, Am, F, G, C, Am, F, G],
    lines: [
      { text: 'But|ter on the toast a|gain', at: [0, 1, 2, 3, 4, 6, 8], notes: [76, 76, 74, 72, 76, 74, 72] },
      { text: 'Ket|tle’s sing|ing num|ber ten', at: [0, 1, 2, 3, 4, 6, 8], notes: [69, 72, 69, 72, 74, 72, 71] },
      { text: 'If the morn|ing goes too fast', at: [0, 1, 2, 3, 4, 6, 8], notes: [67, 72, 76, 76, 74, 72, 69] },
      { text: 'Have it o|ver, make it last', at: [0, 1, 2, 3, 4, 6, 8], notes: [69, 69, 72, 69, 71, 72, 74] },
    ],
  },
];

/** Words, each a list of syllables. */
export const words = (l: Line) => l.text.split(' ').map((w) => w.split('|'));
export const spoken = (l: Line) => l.text.replaceAll('|', '');
