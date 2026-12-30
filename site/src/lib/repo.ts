import readmeRaw from '../../../README.md?raw';
import changelogMd from '../../../CHANGELOG.md?raw';
import privacyMd from '../../../PRIVACY.md?raw';
import contributingMd from '../../../CONTRIBUTING.md?raw';
import troubleshootingMd from '../../../docs/TROUBLESHOOTING.md?raw';
import setupMd from '../../../docs/SETUP.md?raw';
import customiseMd from '../../../docs/CUSTOMISE.md?raw';
import scriptingMd from '../../../docs/SCRIPTING.md?raw';
import commandsRaw from '../../../docs/COMMANDS.md?raw';
import cargo from '../../../Cargo.toml?raw';
import { section, intro } from './markdown';
import { REPO } from '../../site.config.mjs';

// Windows checkouts have CRLF line endings; Cloudflare's have LF.
const lf = (s: string) => s.replace(/\r\n/g, '\n');
const body = (s: string) => lf(s).replace(/^# .*\n/, '').trim();
const readme = lf(readmeRaw);

export { readme, REPO };
export const privacy = body(privacyMd);
export const contributing = body(contributingMd);
export const cargoVersion = /^version\s*=\s*"([^"]+)"/m.exec(cargo)![1];

export interface Doc {
  slug: string;
  title: string;
  about: string;
  source: string;
  md: string;
  /** Added to heading levels so the page's first level is h2. */
  shift: number;
}

const setup = lf(setupMd);
export const docs: Doc[] = [
  { slug: 'install', title: 'Install', about: 'Download, run, update, and what to do when Windows warns you.', source: 'README.md', md: section(readme, 'Install'), shift: 0 },
  { slug: 'customise', title: 'Customise', about: 'Tabs, Home cards, island style, and how it behaves over games.', source: 'docs/CUSTOMISE.md', md: body(customiseMd), shift: 0 },
  { slug: 'discord', title: 'Link Discord', about: 'Mute, deafen, leave, and set each person’s volume. About five minutes, once.', source: 'docs/SETUP.md', md: section(setup, 'Link Discord'), shift: -1 },
  { slug: 'spotify', title: 'Link Spotify', about: 'Spotify’s own volume, shuffle, repeat, like, playlists and queue.', source: 'docs/SETUP.md', md: section(setup, 'Link Spotify'), shift: -1 },
  { slug: 'agents', title: 'Claude Code and Codex', about: 'See when an agent needs you, and allow or deny what it asks for from the island.', source: 'docs/SETUP.md', md: section(setup, 'Connect an AI agent'), shift: 0 },
  { slug: 'scripting', title: 'Scripting', about: 'Show alerts and progress on the island from your own scripts.', source: 'docs/SCRIPTING.md', md: body(scriptingMd), shift: 0 },
  {
    slug: 'troubleshooting',
    title: 'Troubleshooting',
    about: 'Blocked downloads, silent controls, late lyrics, and a full reset.',
    source: 'docs/TROUBLESHOOTING.md',
    // Each problem is a bold sentence there; headings make them linkable and searchable here.
    md: body(troubleshootingMd).replace(/^\*\*(.+?)\.\*\* */gm, '## $1\n\n').trim(),
    shift: 0,
  },
];

export interface Version { version: string; md: string }
export const versions: Version[] = [...lf(changelogMd).matchAll(/^## (\d+\.\d+\.\d+)\s*$([\s\S]*?)(?=^## |(?![\s\S]))/gm)].map((m) => ({
  version: m[1],
  md: m[2].trim(),
}));
if (!versions.length) throw new Error('No versions found in CHANGELOG.md');

export const signingMd = section(readme, 'Code signing policy');
export const buildMd = section(readme, 'Build from source');
export const shortcutsMd = section(readme, 'Controls & Shortcuts');
/** Only the table: the page has its own words above it. */
export const commandsMd = body(commandsRaw).replace(/^[^|]*/, '');
export { intro };
