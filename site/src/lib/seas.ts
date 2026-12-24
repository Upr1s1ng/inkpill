// The painted sea (assets/sea.py): by day and by night, each cut wide, and tall for phones held upright.
import { getImage } from 'astro:assets';
import day from '../assets/sea.jpg';
import dayTall from '../assets/sea-tall.jpg';
import night from '../assets/sea-night.jpg';
import nightTall from '../assets/sea-night-tall.jpg';

export const UPRIGHT = '(max-aspect-ratio: 1/1)';
export const uprightSizes = 'max(100vw, 47vh)';
// Dark gradients show banding sooner, hence the higher quality at night.
export const seas = await Promise.all(([['light', day, dayTall, 62], ['dark', night, nightTall, 74]] as const).map(async ([theme, wide, tall, quality]) => ({
  theme,
  wide: (await getImage({ src: wide, widths: [1000, 1600, 2200, 2880], format: 'avif', quality })).srcSet.attribute,
  tall: (await getImage({ src: tall, widths: [600, 900, 1170], format: 'avif', quality })).srcSet.attribute,
  jpg: await getImage({ src: wide, width: 1600, format: 'jpg', quality: 80 }),
})));
