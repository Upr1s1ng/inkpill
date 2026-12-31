# Inkpill website

Static Astro site. Most text comes straight from the repository when the site is built: `README.md`, `CHANGELOG.md`, `PRIVACY.md`, `CONTRIBUTING.md` and the guides in `docs/`. Edit those, not the site. If a heading the site needs is renamed, the build stops and names it.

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
| `src/scripts/water.ts` | Moves the sea over its still picture (WebGL): swell, clouds, the lamp, rings under the pointer. Without WebGL, or with reduced motion, the picture stays |
| `src/scripts/day.ts` | The day on the home page: scrolling moves the clock, the light and the island. The moments themselves are in `Island::moment` in `engine/src/demo.rs`, in the same order as in `index.astro` |
| `src/scripts/home.ts` | The home page's buttons, and the island opening once by itself |
| `assets/sea.py` | Paints the sea, by day or with `night`. `src/assets/sea.jpg` and `sea-night.jpg` are 2880 by 1800, the `-tall` ones 1170 by 2535 |
| `src/styles/site.css` | Grey sea, one ink, by day and by night (`light-dark()`). An island hangs from the top edge of whatever it's on |
| `src/scripts/theme.ts`, `public/theme.js` | The light and dark switch. The page follows the system until someone picks the other one, and the islands follow the page |
| `src/lib/markdown.ts`, `src/lib/repo.ts` | Turn the repository's Markdown into pages |
| `src/lib/release.ts`, `src/scripts/release.ts` | Latest release. The browser asks GitHub for the version, size, hash and new changelog entries each time a page opens, so a release needs no deploy |
| `public/_redirects` | `/rss.xml` leads to GitHub's own release feed |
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

The site is at <https://inkpill.pages.dev>, a Cloudflare Pages project called `inkpill`. Pushes don't deploy it, and a new app version doesn't need it. After changing the site, the guides or the README, run this from `site/`:

```powershell
$env:SITE_URL = 'https://inkpill.pages.dev'
npm run build
npx wrangler pages deploy dist --project-name inkpill --branch main
```

Wrangler says it ignores `wrangler.jsonc` here. That's expected: that file is for the older Worker, `inkpill-site`.
