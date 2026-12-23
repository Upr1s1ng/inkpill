import type { ImageMetadata } from 'astro';

// docs/screenshots are the README's pictures; src/shots holds more frames from the same `islet.exe --snapshot` run.
const files = {
  ...import.meta.glob<ImageMetadata>('../../../docs/screenshots/*.png', { eager: true, import: 'default' }),
  ...import.meta.glob<ImageMetadata>('../shots/*.png', { eager: true, import: 'default' }),
};

export const shots: Record<string, ImageMetadata> = Object.fromEntries(
  Object.entries(files).map(([path, img]) => [path.split('/').pop()!.replace('.png', ''), img]),
);

// `--snapshot` frames have a margin around the island. These are its edges in pixels: left, right, bottom, corner.
const SMALL: Record<string, [number, number, number, number]> = {
  notification: [32, 600, 95, 26],
  'peek-screenshot': [32, 600, 83, 26],
  volume: [38, 502, 59, 20],
  job: [30, 372, 47, 20],
  'collapsed-lyrics': [42, 634, 43, 20],
};

/** The CSS that crops a frame to the island itself. Windows and full screens are left whole. */
export function frame(name: string) {
  const img = shots[name];
  if (img.width >= 1100) return { whole: true, style: '' };
  const [l, r, b, c] = SMALL[name] ?? [46, img.width - 46, img.height - 18, 50];
  const pct = (n: number, of: number) => `${((n / of) * 100).toFixed(3)}%`;
  const w = r - l;
  return {
    whole: false,
    style: `--ar:${w}/${b};--iw:${pct(img.width, w)};--ix:-${pct(l, w)};--rx:${pct(c, w)};--ry:${pct(c, b)};${SMALL[name] ? `max-width:${w}px` : ''}`,
  };
}
