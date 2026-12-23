import type { ImageMetadata } from 'astro';

// docs/screenshots are the README's pictures; src/shots holds more frames from the same `islet.exe --snapshot` run.
const files = {
  ...import.meta.glob<ImageMetadata>('../../../docs/screenshots/*.png', { eager: true, import: 'default' }),
  ...import.meta.glob<ImageMetadata>('../shots/*.png', { eager: true, import: 'default' }),
};

export const shots: Record<string, ImageMetadata> = Object.fromEntries(
  Object.entries(files).map(([path, img]) => [path.split('/').pop()!.replace('.png', ''), img]),
);
