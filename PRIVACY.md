# Privacy

Inkpill runs locally and has no telemetry, accounts or analytics. It makes only these network calls:

| Host | When | What is sent |
| :-- | :-- | :-- |
| `lrclib.net`, `music.163.com` | A song plays and lyrics are enabled | Track title, artist, album, duration |
| `api.mymemory.translated.net` | You use `tr <text>` in the command bar, or turn on *Translate lyrics* (off by default) | The text to translate and the language codes |
| `api.frankfurter.dev` | You type a currency conversion in the command bar | Currency codes only (cached 12 h) |
| `geocoding-api.open-meteo.com`, `api.open-meteo.com` | You type `weather <city>`, or set a city for the Home weather card (then refreshed in the background) | The city name and the coordinates it resolves to |
| local pipe `\\.\pipe\inkpill` | Other programs push peeks (`--notify`, `--progress`, `--status`, `--clear`) | Inbound only, local user, no remote clients |
| local pipe `\\.\pipe\inkpill-agents-<your account>` | Only while Claude Code or Codex is connected (off by default) | See below. Only programs of your Windows account can open it; nothing leaves the PC |
| local pipe `\\.\pipe\inkpill-ask-<your account>` | A script asks a question with `--ask` | The question and the buttons to the island, your choice back. Only programs of your Windows account can open it; nothing leaves the PC or is saved |
| `api.github.com`, `github.com` | Update check (every 12 h, can be turned off) and update download | Nothing personal; asset hash is verified |
| `api.spotify.com`, `accounts.spotify.com` | Only if you link Spotify | OAuth (PKCE) tokens, playback commands |
| The server in your calendar link (for example `calendar.google.com`) | Only if you paste a link in Settings > Integrations, then every 15 minutes | The request for that link, nothing else |
| A page on this PC, reachable from your own network | Only if you turn on *Send to phone* (off by default) and press *To phone* | The files you chose, to the first phone that opens the page. It ends after 10 minutes. The transfer is not encrypted. See `docs/SEND_TO_PHONE.md` |
| Discord (local pipe `discord-ipc-N`) | Only if you link Discord | Local RPC to your own Discord client; nothing leaves the PC except Discord's own OAuth exchange |
| Web search | Only when you press Enter on a search | Your query, opened in your browser |

If you turn on *Bars follow the sound*, Inkpill measures the loudness of what the PC is playing. The sound is not saved or sent anywhere.

Settings > About shows how much data went to each host since Inkpill started.

If you turn on notification mirroring, Inkpill reads Windows notifications locally to show and list them. The list is kept in memory until you clear it, turn mirroring off or close Inkpill. Nothing of it is saved or sent anywhere. Inkpill also looks for one-time codes in them, on this PC, to offer a *Copy code* button. A code is never logged, and copying marks it so that clipboard histories and other devices leave it out.

If you connect Claude Code or Codex (Settings > Integrations), Inkpill adds hooks to that program's own settings file, after showing you every line and saving a copy. The program then starts `inkpill.exe --hook` at each step and hands it what it hands every hook, which can include your prompts, commands and file contents. Inkpill passes on only the kind of step, the name of the tool and of the project folder, the session's number and which window it runs in, and for a permission request what is being asked, to the island on the same PC. None of it is saved or sent anywhere. *Claude Code limits* reads the percentages Claude Code gives its status line. Inkpill never reads or uses the sign-in of either program.

A calendar link lets anyone who has it read your calendar, so Inkpill treats it like a password: it is stored encrypted for your Windows account, never shown again, never written to a log and never part of exported settings. The last version of the calendar is kept in the data folder, encrypted the same way, so that events show before the next check. *Remove* deletes both.

Search asks the index Windows itself keeps for the names of files, on this PC. The list of installed apps is saved in the data folder so that it appears at once. *Copy its text* on a picture uses the text recognition built into Windows, on this PC.

Clipboard history leaves out what an app marks as private, password managers (known by their program and by their window title) and the programs you list in Settings > General. To paste an entry, Inkpill puts it on the clipboard and presses Ctrl+V in the window you were in.

Auto-hide by app and the thin line over games look at the name of the program in front, and at Windows' own list of games. Neither is saved or sent anywhere.

Data stored in `%LOCALAPPDATA%\Inkpill`: config, tasks, shelf, lyric cache, link tokens (encrypted with Windows DPAPI for your user account), copied pictures (`clips`; unpinned ones are deleted at the next start), pinned clipboard entries (encrypted), the calendar link and the last copy of that calendar (both encrypted), names of installed apps (`apps.txt`), `crash.log` (panic messages only), `logs/inkpill.log` (warnings only unless started with `--verbose`). Nothing is uploaded automatically.
