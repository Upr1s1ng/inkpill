<p align="center"><img src="assets/icon.png" width="112" alt="Inkpill icon"/></p>

# Inkpill — a Dynamic Island for Windows 10 & 11

[![Release](https://github.com/Upr1s1ng/inkpill/actions/workflows/release.yml/badge.svg)](https://github.com/Upr1s1ng/inkpill/actions/workflows/release.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078d4)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust-orange)
![AI assisted](https://img.shields.io/badge/made%20with-AI%20assistance-8a5cf6)

A small, fast, hardware-accelerated **Dynamic Island** that lives at the top of your screen: now playing with live karaoke lyrics, volume and brightness HUDs, timers, tasks, water reminders, a file shelf, a command bar and more. Written in **pure Rust** with Direct2D and DirectWrite. No Electron, no WebView. Closed, with a song and its lyrics playing, it takes about 3 % of one processor core and 20 MB of memory of its own ([numbers](#how-much-it-uses)).

![Inkpill in use: a song with lyrics, the open island, the command bar and a question from a script](docs/demo.gif)

> **Made with AI.** This project was designed, written and is maintained by **Claude (Anthropic's AI coding agent) working with its human owner**, [@Upr1s1ng](https://github.com/Upr1s1ng). Most of the code, the documentation and the commit history are AI-generated and human-directed. Everything is open source: read it, test it, and file issues like with any other project. See [AI disclosure](#ai-disclosure).

---

## Contents

[Features](#features) · [How much it uses](#how-much-it-uses) · [Similar apps](docs/COMPARISON.md) · [Install](#install) · [Setup for optional features](#optional-setup) · [Customise](#customise-everything) · [Shortcuts](#controls--shortcuts) · [Build](#build-from-source) · [Privacy](#privacy--network-use) · [Contributing](#contributing) · [AI disclosure](#ai-disclosure)

## Features

<table>
<tr>
<td width="50%"><img src="docs/screenshots/music.png" alt="Music tab"/><br/><b>Music</b> — album art, seek, per-app volume (Spotify's own mixer slider), and karaoke lyrics that light up as they're sung.</td>
<td width="50%"><img src="docs/screenshots/controls.png" alt="Controls tab"/><br/><b>Controls</b> — master volume, brightness (laptop panels and DDC/CI monitors), quick switches, per-app mixer, sound output and microphone.</td>
</tr>
<tr>
<td><img src="docs/screenshots/command-bar.png" alt="Command bar"/><br/><b>Command bar</b> — maths, unit and currency conversion, timers, launching apps.</td>
<td><img src="docs/screenshots/settings.png" alt="Settings"/><br/><b>Settings</b> — its own window (gear icon or tray menu): choose which tabs and Home widgets exist, how long alerts stay, island style, Discord / Spotify links, updates.</td>
</tr>
</table>

- **Collapsed island** shows what matters: the song title or the **current lyric line** (the island resizes to fit each line, in sync with the slide), timer countdowns, clock, battery, privacy dots when a mic or camera is in use.
- **Your slots:** at rest the island has a left, a centre and a right slot. Pick each one in **Settings > Closed island**: clock, date, battery, device battery, weather, next event, next task, processor, memory, network, water, focus, AI limit, eyes or nothing.
- **Two things at once:** the more important one takes the island, the other sits in a small bubble beside it. Click the bubble to swap them.
- **Auto-hide:** always, over maximised windows, or over apps you list. Point at the top edge to bring the island back; alerts still slide in.
- **Several displays:** pick one, or let the island follow the pointer.
- **Your own lyrics**: drop an `Artist - Title.lrc` file into `%LOCALAPPDATA%\Inkpill\lyrics` and it overrides every online source for that song.
- **Live lyrics** are fetched from [lrclib](https://lrclib.net) with fallbacks (fuzzy matching, then NetEase Music) and cached locally. Lyrics are opt-in (button on the Music tab) and the choice is remembered. A karaoke edge lights each word as it's sung. *Full screen* fills the display with them, and *Translate lyrics* (Settings > Music & Focus) adds your language under each line.
- **Peeks and HUDs:** volume, brightness, Caps Lock, keyboard layout, charger plugged/unplugged, low battery, audio device switched, finished downloads (with *Open*), copied screenshots (with *Save*), USB / Bluetooth / Wi-Fi / VPN changes, water and task reminders.
- **Bluetooth batteries:** the level in the connect alert, a list in Controls, and one warning at 20%. Devices that don't report a level show none.
- **AI agents (opt-in):** a dot while Claude Code or Codex works, a clear note when it needs you, is done or has failed, and a card to allow or deny what it asks for.
- **Notifications (opt-in):** Windows notifications on the island with the app's logo, *Open* and per-app mute. One-time codes get a *Copy code* button and stay out of the clipboard history. The bell lists what came in, in memory only. To stop Windows showing its own pop-ups as well, use **Settings > Alerts > Windows' own pop-ups**.
- **Quick controls:** Wi-Fi, Bluetooth, microphone mute, dark mode, keep the PC awake for a while (a cup on the island shows it), and which speakers and microphone Windows uses.
- **Live activities:** call timer for meeting apps, browser downloads, and progress sent by your own scripts. Alerts queue up; swipe up or right-click to dismiss. Meetings, notifications, downloads and low battery that arrive while the island is open or hidden are kept and shown together afterwards. Windows' *Do not disturb* is respected, quiet hours start and end when you like, and messages wait while a focus round runs.
- **Scripts can ask:** `inkpill.exe --ask "Deploy?" --buttons Yes,No` puts a question on the island, waits for your click and prints the answer ([how](#live-activities-push-peeks-from-scripts)).
- **Keyboard and Narrator:** Tab, arrows, Enter and Esc work in the open island and in Settings; Narrator reads alerts.
- **Search:** installed apps, files, open windows, copied text, settings and commands in one list. Arrow keys choose, `Enter` opens, `Ctrl+Enter` shows a file in its folder.
- **Calendar (opt-in):** copy your calendar's private iCal link and press *Paste link* in **Settings > Integrations**. Today's events on Home, a countdown on the closed island, and a *Join* button on the alert.
- **Tabs:** Home (weather and system cards, in the order you pick; search, now playing, week strip, gauges, quick launch), Music, Tasks (natural times like `Gym 7pm`), Focus (Pomodoro, timer, stopwatch with laps), Water, Shelf & Clipboard (drag files in and out), Controls, Settings.
- **Clipboard history:** click an entry to paste it into the window you were in, search it, drag text out, pin what should survive a restart, and list programs that are never recorded.
- **Shelf:** zip files, share them, resize or convert pictures, copy the text in a picture. The original is never changed. With *Send to phone* on (off by default), scan a code to get the files on your phone over your own Wi-Fi ([how it is protected](docs/SEND_TO_PHONE.md)).
- **Light:** about 3 % of one processor core and 20 MB of memory while closed with a song playing. See [how much it uses](#how-much-it-uses), including what it costs while open.
- **Gaming-safe:** hides over fullscreen apps, never steals focus, clicks outside the island pass through. Optional exclusion from screen capture (OBS, Zoom, Teams).

<details>
<summary><b>Command bar cheat sheet</b></summary>

| Type | You get |
| --- | --- |
| `12*8+3`, `2^10`, `sqrt(144)`, `15% of 80` | the result (Enter copies it) |
| `5 km to mi`, `72 f in c`, `2 gb to mb` | unit conversion |
| `20 usd to eur`, `£50 to jpy` | currency conversion (≈30 currencies, ECB rates) |
| `t 20m`, `timer 1h30m tea` | starts a quick timer |
| `sw` | starts the stopwatch |
| `color #ff8800`, `:fire`, `255 to hex`, `uuid`, `pw 20`, `b64 text` | colour converter, emoji, number bases, id/password generator, base64 (Enter copies) |
| `flip`, `roll 2d6`, `rand 1 100`, `lorem 20` | coin, dice, random number, placeholder text |
| `upper/lower/title/slug text`, `count text`, `urlenc/urldec text` | text tools |
| `epoch 1700000000`, `date +30d`, `days until 2027-01-01` | timestamps and date maths |
| `win chrome` | window switcher: Enter brings the matching window to the front |
| `next` / `agenda`, `join` | next event from the calendar you connected, or from `%LOCALAPPDATA%\Inkpill\calendar.ics` (or a path in `calendar_path.txt`); `join` opens its Teams/Zoom/Meet link; a peek appears 5 min before. Time zones, repeating events (daily to yearly), skipped dates and all-day events are understood |
| `weather colombo` | current weather for the city you type (Open-Meteo; only the city name is sent) |
| `set accent #ff8800`, `set city colombo` | custom accent colour, city for the Home weather card (`set city off` removes it) |
| `open notepad`, `open github.com` | launches a pinned app, alias, site or path |
| `snip`, `pick` | screenshot, or the colour under the pointer (Enter, then click) |
| `tr good night to german` | translation (Enter translates and copies it) |
| `? anything` | forces a web search |

</details>

## How much it uses

Version 0.1.88 beside 0.1.87, running at the same moment on the same PC (Windows 11, one 1080p screen at 100 %), measured on 30 December 2026. Processor time is a share of **one** core. Memory is private memory, lowest to highest.

| | 0.1.87 | 0.1.88 | 0.1.88, *Graphics card* |
| --- | --- | --- | --- |
| Closed, nothing playing | 2.3 %, 15-18 MB | 1.4 %, 12-14 MB | 1.3 %, 19-20 MB |
| Closed, a song playing | 7.1 %, 24-35 MB | 1.4 %, 19 MB | 3.5 %, 47-171 MB |
| Closed, a song with lyrics | 13.4 %, 25-38 MB | 2.8 %, 18-20 MB | 6.8 %, 69-176 MB |
| Open on Home, a song playing | 62 %, 40-45 MB | 62 %, 32-40 MB | 17 %, 136 MB |

The island is drawn by the processor unless you choose **Appearance > Drawing > Graphics card**. That saves about 100 MB of graphics driver and is the cheaper way while the island is closed. A song that switches between one and two rows at every line (large lyric text) took 7.1 %, against 17.6 % before. An open island is costly to draw that way, so if you keep it pinned open, choose the graphics card.

How it was measured: copies running off-screen with an invented song, 60 seconds for each closed state and 40 seconds for the open one, after a pause to settle. The PC was busy with other work at the time, and figures move by a few points from run to run. Yours will differ.

## Install

1. Download `inkpill.exe`, or the portable zip `inkpill-portable-x64.zip` (extract anywhere and run; settings stay in the `data` folder beside it, delete `portable.txt` to use AppData) from **[Releases](https://github.com/Upr1s1ng/inkpill/releases)**.
2. Run it. Three short steps ask how the island should look, what it shows while closed and which extras you want; skip any of them. Inkpill sits at the top of the screen; right-click the island or the tray icon for *Start with Windows* and *Quit*.

**With Scoop:** `scoop bucket add inkpill https://github.com/Upr1s1ng/inkpill`, then `scoop install inkpill/inkpill`. `scoop update inkpill` updates it.

**Updating.** After the first install Inkpill updates itself: *Settings → Updates* checks the latest GitHub Release (automatically every 12 h unless you turn *Auto-check* off) and **Install & restart** downloads `inkpill.exe`, verifies it against the release's `SHA256SUMS.txt`, swaps it in and relaunches. Nothing installs without your click. Store (MSIX) installs update through the Store.

**Windows SmartScreen / Smart App Control.** Builds are not signed with a paid certificate unless the release says so. If Windows shows *"Windows protected your PC"* click **More info → Run anyway**. If *Smart App Control* is **On**, Windows blocks every unsigned program: either build it yourself (below) or turn that feature off. You can verify a download came from this repository's CI with `gh attestation verify inkpill.exe --owner Upr1s1ng`. Details: [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md).

**Build it locally with nothing installed:** download [`build-local.cmd`](build-local.cmd) (or clone the repo) and double-click it. It fetches a private Rust toolchain and linker into a `build-tools` folder, builds, and leaves `inkpill.exe` beside it. Smart App Control can still block the downloaded compiler tools; if so, only turning that feature off helps.

## Optional setup

Inkpill works fully out of the box. Discord and Spotify need a free developer app **of your own**, because Discord and Spotify only allow remote control through an app you own (a shared one would hit their per-app limits). Each guide below takes about five minutes, is done once, and keeps everything on your PC.

| I want... | Guide | You need |
| --- | --- | --- |
| Mute / deafen / leave, see who is in the call, per-person volume | [Link Discord](#link-discord) | Discord **desktop** app |
| Spotify's real in-app volume, shuffle, repeat, like, playlists | [Link Spotify](#link-spotify) | Spotify **Premium** |
| See when Claude Code or Codex needs you, and answer from the island | [Connect an AI agent](#connect-an-ai-agent) | Claude Code or Codex on this PC, one click |

> **Before you start:** open Inkpill's Settings window (click the gear icon, or right-click the tray icon > *Settings*) and go to the **Integrations** page. The *Connect* buttons are there.

### Link Discord

<img src="docs/screenshots/discord.png" alt="Discord tab" width="560"/>

**What you get:** a **Discord** tab showing your voice channel and who is in it, with **Mute / Deafen / Leave**, your own **Mic** and **Speakers** sliders, and a volume slider (and mute) for **each person**. Optional avatars of whoever is talking appear beside the island.

#### Part 1: create the Discord app (website)

1. Go to the [Discord Developer Portal](https://discord.com/developers/applications) and sign in.
2. Click **New Application** (top right).
3. Name it `Inkpill`, tick the terms box, click **Create**.
4. In the left menu click **OAuth2**.
5. Find the **Redirects** box. Click **Add Redirect** and type exactly:
   ```
   http://localhost
   ```
6. Click **Save Changes** at the bottom of the page.
7. On the same page, copy the **Client ID** (a long number) and keep it somewhere handy.
8. Click **Reset Secret**, confirm, and copy the **Client Secret**. Discord shows it only once.

#### Part 2: give the two values to Inkpill

1. Make sure the **Discord desktop app** is running (the website version does not work).
2. In Inkpill: **Settings > Integrations > Discord > Connect**. Notepad opens with a file called `discord.json`.
3. Paste your values between the quotes:
   ```json
   {
     "client_id": "123456789012345678",
     "client_secret": "your-secret-here"
   }
   ```
4. Save the file (`Ctrl+S`) and close Notepad.
5. Within a few seconds Discord shows an **Authorize** window. Click **Authorize**.
6. Open Inkpill's **Discord** tab. In Settings the row now says **Linked**.

Join a voice channel and the tab fills in. To undo everything press **Unlink** in the same row.

**Only the owner of the Discord app can authorize it, which is you. You do not need to share anything with friends.**

<details>
<summary><b>Discord is not working?</b></summary>

| What you see | Fix |
| --- | --- |
| *Redirect mismatch* | In the portal, OAuth2 > Redirects must contain exactly `http://localhost`, and you must have pressed **Save Changes**. |
| *Invalid Client ID* | You pasted the secret, or an incomplete number. The Client ID is the long number at the top of the OAuth2 page. |
| No Authorize window | Use the Discord **desktop** app, keep it running, and wait ~10 seconds. If you closed the window by accident press **Unlink**, then **Connect** again. |
| *Not in a call* while you are in one | Leave and rejoin the channel once after linking. |
| Per-person sliders do nothing | They only change what *you* hear. If they still fail, press **Unlink** and link again so the voice permissions are re-granted. |

Your secret and token stay in `%LOCALAPPDATA%\Inkpill` (the token is encrypted with Windows DPAPI). The Home tab can also show a small mute/deafen card (**Settings > Integrations > Discord controls on Home**).

</details>

### Link Spotify

**What you get:** Spotify's **real in-app volume slider** on the Music and Home tabs (Windows alone can only move the mixer volume), plus **shuffle, repeat, like**, a **playlist drawer** (play, pin, add the current song), an **Up next** queue, and command-bar `sp <song>`, `queue <song>`, `play <playlist>`.

**Requirements:** a **Spotify Premium** account (Spotify only allows remote volume control for Premium, and developer apps need it too). Without linking, Inkpill still shows what is playing and moves Spotify's mixer volume.

#### Part 1: create the Spotify app (website)

1. Go to the [Spotify Developer Dashboard](https://developer.spotify.com/dashboard) and log in with the account you listen with.
2. Click **Create app**.
3. **App name:** `Inkpill`. **App description:** anything, e.g. `Inkpill volume control`.
4. **Redirect URIs:** paste exactly the line below and click **Add**:
   ```
   http://127.0.0.1:43821/callback
   ```
   (Inkpill also copies this line to your clipboard when you first press *Connect*, so you can simply paste it.)
5. Under *Which API/SDKs are you planning to use?* tick **Web API**.
6. Tick the terms box and click **Save**.
7. Open your new app, click **Settings**, and **copy the Client ID**. You do not need the secret.

#### Part 2: link it in Inkpill

1. In Inkpill: **Settings > Integrations > Spotify > Connect**. (The first press opens the dashboard and copies the redirect line. If you already did Part 1, go straight on.)
2. With the **Client ID still on your clipboard**, press **Connect** again. Inkpill reads the ID from the clipboard.
3. Your browser opens a Spotify page. Click **Agree**.
4. Come back to Inkpill: the row says **Linked**.
5. Play something in Spotify and open the **Music** tab: the volume slider now moves Spotify's own slider.

**Linked before v0.1.16, or adding songs to playlists doesn't work?** Press **Connect** once more to grant the newer playlist permissions.

<details>
<summary><b>Spotify is not working?</b></summary>

| What you see | Fix |
| --- | --- |
| *Port 43821 is busy* | Another program is using that port. Close it (or restart your PC) and press **Connect** again. |
| *INVALID_CLIENT* or a redirect error in the browser | The Redirect URI in the dashboard must be exactly `http://127.0.0.1:43821/callback`: **127.0.0.1**, not `localhost`, no trailing slash. Save the app again. |
| *Connect* does nothing the second time | Your clipboard no longer holds the Client ID. Copy it again from the app's **Settings** page in the dashboard. |
| Slider does not move Spotify | Spotify must have an active device: press play once in the Spotify app. |
| Volume control is greyed out in Spotify | Some devices (phones, some speakers) refuse remote volume; Inkpill then falls back to the Windows mixer. |

**Unlink** removes the saved Client ID and tokens (`%LOCALAPPDATA%\Inkpill\spotify*.json`).

</details>

### Connect an AI agent

1. **Settings > Integrations > Claude Code (or Codex) > Connect.** Inkpill shows the exact lines it will add to that program's settings file and where it saves a copy of the file. Nothing is written until you press **Add it**.
2. Codex only: type `/hooks` in Codex once and trust the new entries.
3. Sessions you start from now on show on the island.

When an agent asks for permission, a card shows the whole command or file; scroll if it is long. **Allow** and **Deny** count for that one request, and rules in the agent's own settings still win. If you don't answer within 8 seconds (adjustable), put the card away, or Inkpill isn't running, the agent asks in its own window as always. With several requests, they come one after the other.

**Claude Code limits** (same page) shows how much of the 5-hour and 7-day limits is used. It stands in front of your status line, which goes on working. Claude Code only gives these numbers to subscribers, after the first answer.

**Disconnect** takes out only what Inkpill added.

### Games

By default Inkpill hides itself while a fullscreen app (a game, a video, a presentation) is in front and returns when you switch away, so it never gets in the way of alt-tabbing. Turn that off with **Settings > Hide in fullscreen apps** if you want it over borderless-window games. Inkpill never takes keyboard focus either way.

**Thin line over games** (Settings > Closed island, off by default) shows one small line at the top of a borderless game instead: time, timer, battery, processor and graphics load, and who is talking on Discord. Clicks go through it. It cannot show over exclusive fullscreen, and like any overlay it can cost a little speed. A game that isn't recognised can be added to a list there.

## Customise everything

- **Reorder the header tabs** by dragging one sideways; the order is remembered.
- **Mute / deafen badge**: while you are muted or deafened in a Discord call, a small red mic or headset icon appears just left of the island (**Settings > Mute / deafen badge by island** to turn it off).

Settings → **Show tabs** hides any tab. **Home shows** toggles each Home widget (clock, week strip, task / water / focus gauges, quick launch, player), and the Home layout re-flows to fill the space. **Alerts stay** sets how long banners linger. **Style** switches between Edge (attached to the top edge), floating Pill and Minimal. **Closed island** has its own page: what each slot shows, the small ring beside the clock (water, tasks or off), and auto-hide. **Movement** is Springy, Quick or Calm. Everything is saved to `%LOCALAPPDATA%\Inkpill\config.json`.

## Controls & Shortcuts

| Action | Trigger |
| --- | --- |
| Expand / collapse | Hover the island (or click if *Open on hover* is off), `Ctrl+Alt+N` |
| Click a tab or button under the island | Just click it: the island fades and lets the click through |
| Use the island while it covers something | Hold `Ctrl`, or rest the pointer against the top edge of the screen |
| Hide / show | `Ctrl+Alt+D` |
| Web search / command bar (matching commands are listed as you type) | `Ctrl+Alt+Space` |
| Previous / next tab | `Ctrl+Alt+Left` / `Ctrl+Alt+Right` (opens the island if closed) |
| Volume | Scroll over the collapsed island |
| Switch tabs | Scroll over the tab bar |
| Play / pause | Middle-click the island |
| Mute the microphone | `Ctrl+Alt+U`, with *Settings > General > Extra shortcuts* on |
| Clipboard history | Click pastes an entry, `Shift`+click only copies it, drag takes it out |
| Search results | Arrow keys and `Enter`; `Ctrl+Enter` shows a file in its folder |
| Shelf | Drag files over the island; drag them back out |
| Menu | Right-click the island or tray icon |

To change a shortcut, click it in *Settings > General* and press the new keys. If another app already holds a shortcut, it says so there.

## Build from source

Requires Rust (stable, MSVC toolchain) on Windows 10/11.

```powershell
git clone https://github.com/Upr1s1ng/inkpill
cd inkpill
cargo build --release
.\target\release\inkpill.exe
```

- `cargo test` runs the unit tests (parsers, command bar, lyrics, state machine).
- `inkpill.exe --snapshot <folder>` renders every UI state to PNG **without showing a window**, which is how the screenshots above are made and the easiest way to work on the UI.
- Live probes for hardware (Discord, brightness events, lyrics sources) are `#[ignore]`d tests: `cargo test <name> -- --ignored --nocapture`.

Source layout: `src/os` (window, Direct2D, drag and drop), `src/ui` (shell drawing, icons), `src/modules` (media, lyrics, audio, brightness, Discord, devices, tasks, timers…), `src/state.rs` (state machine and springs), `src/config.rs`.

## Privacy & network use

Inkpill has no telemetry and no account. It makes these requests, only when the feature is used:

| Feature | Host | What is sent |
| --- | --- | --- |
| Lyrics | `lrclib.net`, `music.163.com` | track title, artist, album, duration |
| Translation (`tr <text>`, or *Translate lyrics*, off by default) | `api.mymemory.translated.net` | the text to translate |
| Update check | `api.github.com`, `github.com` | nothing but the request itself (latest release of this repo) |
| Currency conversion | `api.frankfurter.dev` | the currency codes you typed |
| Weather (`weather <city>`, or the Home weather card once you set a city) | `open-meteo.com` | the city you typed |
| Calendar (off until you paste a link) | the server in your own calendar link | the request for that link, every 15 minutes |
| Send to phone (off by default) | none: a page on this PC, for one phone in your own network | the files you chose, not encrypted, for at most ten minutes |
| Discord control | `discord.com` (token exchange), local pipe | your own app's client id/secret |
| AI agents (off by default) | local pipe, this Windows account only | the step, folder and request of your own agent; nothing leaves the PC |
| Spotify volume | `accounts.spotify.com`, `api.spotify.com` | your own app's client id, PKCE tokens |

File search asks the index Windows keeps on this PC, and text in pictures is read by Windows itself. Clipboard history skips password managers and the programs you list, files on the shelf are links (never copied), and the island can be hidden from screen capture.

## Code signing policy

Release binaries are signed with a certificate provided by the [SignPath Foundation](https://signpath.org/), using [SignPath.io](https://signpath.io/) (once the project is approved; until then releases are unsigned).

- **Builds:** signed `inkpill.exe` is produced only by the GitHub Actions workflow in this repository from the tagged source.
- **Roles:** the maintainer ([Upr1s1ng](https://github.com/Upr1s1ng)) is committer, reviewer and approver.
- **Privacy:** see [Privacy & network use](#privacy--network-use). Inkpill sends nothing anywhere except the optional features you enable.

## Contributing

Issues and pull requests are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md). Contributions written with AI help are fine; please say so in the PR and make sure you understand and have tested what you submit.

## AI disclosure

This repository is **created and maintained with AI assistance**. Inkpill was built in collaboration with Anthropic's **Claude** (via Claude Code): Claude wrote most of the Rust, the tests, the CI and these docs under the direction of the project owner, who chose the features, reviews the results and runs the app daily. Commits made by the agent carry a `Co-Authored-By: Claude` trailer. AI-written code can contain mistakes, so treat it like any open-source code: review before trusting, especially anything touching your system (audio, brightness, network, clipboard).

## License

[MIT](LICENSE). Not affiliated with Apple, Discord, Spotify or Microsoft; names are used only to describe compatibility.

## Live Activities (push peeks from scripts)

While Inkpill runs, other programs can show a peek on the island:

```powershell
inkpill.exe --notify "Build finished" "all tests green"
inkpill.exe --progress 40 "Exporting video"
inkpill.exe --status "Building"
inkpill.exe --clear
inkpill.exe --timer 5 "Tea"
```

**Ask a question.** `--ask` waits until you click a button on the island and prints its text:

```powershell
$answer = inkpill.exe --ask "Deploy to production?" --buttons Yes,No --wait 60
if ($answer -eq "Yes") { .\deploy.ps1 }
```

One to four buttons (*Yes* and *No* if you give none) and up to 240 letters of text. `--wait` is in seconds, 300 if you leave it out. The exit code is 0 for an answer, 1 when nobody answered or Inkpill isn't running, and 2 for wrong arguments. The question waits while the island is open, hidden or in Do not disturb. PowerShell only waits when the answer is used, as above; batch files always do.

These write one line to the local pipe `\\.\pipe\inkpill` (current user only, no remote clients), so any tool can do the same: `notify <title>|<subtitle>` or `progress <0-100> <label>`.
