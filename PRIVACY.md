# Privacy

Islet runs locally and has no telemetry, accounts or analytics. It makes only these network calls:

| Host | When | What is sent |
| :-- | :-- | :-- |
| `lrclib.net`, `music.163.com` | A song plays and lyrics are enabled | Track title, artist, album, duration |
| `api.frankfurter.dev` | You type a currency conversion in the command bar | Currency codes only (cached 12 h) |
| `geocoding-api.open-meteo.com`, `api.open-meteo.com` | You type `weather <city>` in the command bar | The city name and the coordinates it resolves to (cached 15 min) |
| local pipe `\\.\pipe\islet` | Other programs push peeks (`--notify`, `--progress`) | Inbound only, local user, no remote clients |
| `api.github.com`, `github.com` | Update check (every 12 h, can be turned off) and update download | Nothing personal; asset hash is verified |
| `api.spotify.com`, `accounts.spotify.com` | Only if you link Spotify | OAuth (PKCE) tokens, playback commands |
| Discord (local pipe `discord-ipc-N`) | Only if you link Discord | Local RPC to your own Discord client; nothing leaves the PC except Discord's own OAuth exchange |
| Web search | Only when you press Enter on a search | Your query, opened in your browser |

Data stored in `%LOCALAPPDATA%\Islet`: config, tasks, shelf, lyric cache, link tokens (encrypted with Windows DPAPI for your user account), `crash.log` (panic messages only), `logs/islet.log` (warnings only unless started with `--verbose`). Nothing is uploaded automatically.
