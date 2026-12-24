# Inkpill website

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
| `engine/` | The app's own interface code (`../src/ui` and friends) compiled to WebAssembly, so the islands on the page are the real thing. `src/demo.rs` feeds it made-up songs and sample data |
| `src/engine/inkpill.wasm` | The built engine. Committed, because Cloudflare's build has no Rust |
| `src/scripts/canvas.ts` | Draws the engine's shapes and text on a canvas |
| `src/scripts/isle.ts` | One island: pointer, touch, keyboard, typing, pausing off screen |
| `src/scripts/home.ts` | The home page's buttons |
| `assets/sea.py` | Paints the sea, by day or with `night`. `src/assets/sea.jpg` and `sea-night.jpg` are 2880 by 1800, the `-tall` ones 1170 by 2535 |
| `src/styles/site.css` | Grey sea, one ink, by day and by night (`light-dark()`). An island hangs from the top edge of whatever it's on |
| `src/scripts/theme.ts`, `public/theme.js` | The light and dark switch. The page follows the system until someone picks the other one, and the islands follow the page |
| `src/lib/markdown.ts`, `src/lib/repo.ts` | Turn the repository's Markdown into pages |
| `src/lib/release.ts`, `src/scripts/release.ts` | Latest release, at build time and in the browser |
| `src/shots/` | Extra frames from `inkpill.exe --snapshot`, beside `docs/screenshots`. `src/lib/shots.ts` crops each one to the island. `light/` has every frame in the app's light theme, cut by `assets/light_shots.py`: run it again when a screenshot changes, or the build stops |
| `public/_headers` | Security headers. Scripts and requests to new hosts must be allowed here |
| `og.html` | Source of `public/og.png`, the picture shown when the site is shared |

## When the app's interface changes

Rebuild the engine so the site matches, then commit `src/engine/inkpill.wasm`:

```powershell
rustup target add wasm32-wasip1
npm run engine
```

`engine/build.rs` copies the app's source and leaves out the parts that need Windows. If the app starts using something the engine doesn't know, the build stops and names it.

## Deploy to Cloudflare

Once, in the [Cloudflare dashboard](https://dash.cloudflare.com):

1. **Workers & Pages > Create application > GitHub**, then pick `Upr1s1ng/inkpill`.
2. Fill in:
   - Project name: `inkpill-site` (must match `wrangler.jsonc`)
   - Production branch: `main`
   - Build command: `npm run build`
   - Deploy command: `npx wrangler deploy`
   - Root directory: `site`
   - Build variable: `SITE_URL` = `https://your-domain`
3. **Save and Deploy**, then check the `workers.dev` address it gives you.
4. Open the Worker's **Domains** tab, choose **Add Domain** and enter the domain. It must be an active zone in the same Cloudflare account, with no CNAME record on that name. Cloudflare adds the DNS record and certificate.
5. **Settings > Build > Build watch paths**, include: `site/*`, `README.md`, `CHANGELOG.md`, `PRIVACY.md`, `CONTRIBUTING.md`, `docs/*`, `Cargo.toml`.

Every push to `main` that touches those paths then builds and deploys.
