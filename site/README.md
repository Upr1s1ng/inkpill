# Islet website

Static Astro site. Most text comes straight from the repository when the site is built: `README.md`, `CHANGELOG.md`, `PRIVACY.md`, `CONTRIBUTING.md` and `docs/TROUBLESHOOTING.md`. Edit those, not the site. If a heading the site needs is renamed, the build stops and names it.

```powershell
cd site
npm ci
npm run dev
```

Site changes need no app version bump or release tag.

## Where things are

| Path | What |
| --- | --- |
| `site.config.mjs` | The domain (`SITE_URL`) and repository address |
| `src/scripts/island.ts` | The live island; uses the same spring values as `src/state.rs` |
| `src/scripts/home.ts` | The home page: records, lyrics, command bar, alerts, water, tour |
| `src/scripts/songs.ts`, `player.ts` | Three made-up songs and the small synthesiser that plays them (no audio files) |
| `src/scripts/command.ts` | The part of the command bar that works on the page |
| `src/components/Sleeves.astro` | The record sleeves |
| `src/styles/site.css` | One black ink on flat colours. Black shapes hang from a top edge: square top, round bottom |
| `src/lib/markdown.ts`, `src/lib/repo.ts` | Turn the repository's Markdown into pages |
| `src/lib/release.ts`, `src/scripts/release.ts` | Latest release, at build time and in the browser |
| `src/shots/` | Extra frames from `islet.exe --snapshot`, beside `docs/screenshots`. `src/lib/shots.ts` crops each one to the island |
| `public/_headers` | Security headers. Scripts and requests to new hosts must be allowed here |
| `og.html` | Source of `public/og.png` |

## Deploy to Cloudflare

Once, in the [Cloudflare dashboard](https://dash.cloudflare.com):

1. **Workers & Pages > Create application > GitHub**, then pick `Upr1s1ng/islet`.
2. Fill in:
   - Project name: `islet-site` (must match `wrangler.jsonc`)
   - Production branch: `main`
   - Build command: `npm run build`
   - Deploy command: `npx wrangler deploy`
   - Root directory: `site`
   - Build variable: `SITE_URL` = `https://your-domain`
3. **Save and Deploy**, then check the `workers.dev` address it gives you.
4. Open the Worker's **Domains** tab, choose **Add Domain** and enter the domain. It must be an active zone in the same Cloudflare account, with no CNAME record on that name. Cloudflare adds the DNS record and certificate.
5. **Settings > Build > Build watch paths**, include: `site/*`, `README.md`, `CHANGELOG.md`, `PRIVACY.md`, `CONTRIBUTING.md`, `docs/*`, `Cargo.toml`.

Every push to `main` that touches those paths then builds and deploys.
