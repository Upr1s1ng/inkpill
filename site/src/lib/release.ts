// The latest GitHub release, read once per build. The Download page reads it again in the browser.
import { cargoVersion, REPO } from './repo';

export interface Asset { name: string; url: string; size?: number; sha256?: string }
export interface Release { version: string; date?: string; assets: Asset[]; dates: Record<string, string> }

const API = 'https://api.github.com/repos/Upr1s1ng/inkpill/releases?per_page=100';
export const FILES = ['inkpill.exe', 'inkpill-portable-x64.zip'];
/** GitHub redirects this address to the newest release, so it works without the API. */
export const latestUrl = (name: string) => `${REPO}/releases/latest/download/${name}`;

async function load(): Promise<Release> {
  try {
    const token = process.env.GITHUB_TOKEN;
    const r = await fetch(API, {
      headers: { accept: 'application/vnd.github+json', 'user-agent': 'inkpill-site-build', ...(token ? { authorization: `Bearer ${token}` } : {}) },
      signal: AbortSignal.timeout(10_000),
    });
    if (!r.ok) throw new Error(`GitHub answered ${r.status}`);
    const all = ((await r.json()) as any[]).filter((x) => !x.draft && !x.prerelease);
    const last = all[0];
    if (!last) throw new Error('no releases');
    return {
      version: last.tag_name.replace(/^v/, ''),
      date: last.published_at,
      dates: Object.fromEntries(all.map((x) => [x.tag_name.replace(/^v/, ''), x.published_at])),
      assets: FILES.map((name) => {
        const a = last.assets.find((x: any) => x.name === name);
        return { name, url: a?.browser_download_url ?? latestUrl(name), size: a?.size, sha256: a?.digest?.replace(/^sha256:/, '') };
      }),
    };
  } catch (e) {
    console.warn(`  GitHub release data unavailable (${(e as Error).message}); using links to the latest release.`);
    return { version: cargoVersion, dates: {}, assets: FILES.map((name) => ({ name, url: latestUrl(name) })) };
  }
}

export const release = await load();
export const mb = (bytes: number) => `${(bytes / 1e6).toFixed(2)} MB`;
export const day = (iso: string) => new Date(iso).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' });
