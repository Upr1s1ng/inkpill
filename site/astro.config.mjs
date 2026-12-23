import { defineConfig } from 'astro/config';
import { SITE_URL } from './site.config.mjs';

if (!SITE_URL) console.warn('\n  SITE_URL is not set: canonical links, the sitemap, RSS and share images need it. See site/README.md.\n');

export default defineConfig({
  site: SITE_URL || 'http://localhost:4321',
  trailingSlash: 'always',
  vite: {
    // Scripts stay in files so the Content-Security-Policy can forbid inline ones.
    build: { assetsInlineLimit: 0 },
    // README.md, CHANGELOG.md and docs/ live one folder up.
    server: { fs: { allow: ['..'] } },
  },
});
