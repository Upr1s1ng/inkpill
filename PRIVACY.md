# Privacy

Inkpill runs locally and has no telemetry, accounts or analytics. It makes only these network calls:

| Host | When | What is sent |
| :-- | :-- | :-- |
| `lrclib.net`, `music.163.com` | A song plays and lyrics are enabled | Track title, artist, album, duration |
| `api.mymemory.translated.net` | You use `tr <text>` in the command bar, or turn on *Translate lyrics* (off by default) | The text to translate and the language codes |
| `api.frankfurter.dev` | You type a currency conversion in the command bar | Currency codes only (cached 12 h) |
| `geocoding-api.open-meteo.com`, `api.open-meteo.com` | You type `weather <city>`, or set a city for the Home weather card (then refreshed in the background) | The city name and the coordinates it resolves to |
| local pipe `\\.\pipe\inkpill` | Other programs push peeks (`--notify`, `--progress`, `--status`, `--clear`) | Inbound only, local user, no remote clients |
| `api.github.com`, `github.com` | Update check (every 12 h, can be turned off) and update download | Nothing personal; asset hash is verified |
| `api.spotify.com`, `accounts.spotify.com` | Only if you link Spotify | OAuth (PKCE) tokens, playback commands |
| Discord (local pipe `discord-ipc-N`) | Only if you link Discord | Local RPC to your own Discord client; nothing leaves the PC except Discord's own OAuth exchange |
| Web search | Only when you press Enter on a search | Your query, opened in your browser |

If you turn on *Bars follow the sound*, Inkpill measures the loudness of what the PC is playing. The sound is not saved or sent anywhere.

Settings > About shows how much data went to each host since Inkpill started.

If you turn on notification mirroring, Inkpill reads Windows notifications locally to show them. Their text is not saved or sent anywhere.

Auto-hide by app and the thin line over games look at the name of the program in front, and at Windows' own list of games. Neither is saved or sent anywhere.

Data stored in `%LOCALAPPDATA%\Inkpill`: config, tasks, shelf, lyric cache, link tokens (encrypted with Windows DPAPI for your user account), copied pictures (`clips`; unpinned ones are deleted at the next start), pinned clipboard entries (encrypted), `crash.log` (panic messages only), `logs/inkpill.log` (warnings only unless started with `--verbose`). Nothing is uploaded automatically.
