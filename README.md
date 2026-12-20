<p align="center"><img src="assets/icon.png" width="112" alt="Islet icon"/></p>

# Islet — a Dynamic Island for Windows 10 & 11

[![Release](https://github.com/Upr1s1ng/islet/actions/workflows/release.yml/badge.svg)](https://github.com/Upr1s1ng/islet/actions/workflows/release.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078d4)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust-orange)
![AI assisted](https://img.shields.io/badge/made%20with-AI%20assistance-8a5cf6)

A small, fast, hardware-accelerated **Dynamic Island** that lives at the top of your screen: now playing with live karaoke lyrics, volume and brightness HUDs, timers, tasks, water reminders, a file shelf, a command bar and more. Written in **pure Rust** with Direct2D and DirectWrite. No Electron, no WebView, no background polling while idle, roughly **16 MB of RAM**.

![Islet home tab](docs/screenshots/home.png)

> **Made with AI.** This project was designed, written and is maintained by **Claude (Anthropic's AI coding agent) working with its human owner**, [@Upr1s1ng](https://github.com/Upr1s1ng). Most of the code, the documentation and the commit history are AI-generated and human-directed. Everything is open source: read it, test it, and file issues like with any other project. See [AI disclosure](#ai-disclosure).

---

> Islet was called *Notch* until v0.1.3 (renamed in v0.1.4). Existing installs update in place and keep their settings.

## Contents

[Features](#features) · [Install](#install) · [Setup for optional features](#optional-setup) · [Customise](#customise-everything) · [Shortcuts](#controls--shortcuts) · [Build](#build-from-source) · [Privacy](#privacy--network-use) · [Contributing](#contributing) · [AI disclosure](#ai-disclosure)

## Features

<table>
<tr>
<td width="50%"><img src="docs/screenshots/music.png" alt="Music tab"/><br/><b>Music</b> — album art, seek, per-app volume (Spotify's own mixer slider), and karaoke lyrics that light up as they're sung.</td>
<td width="50%"><img src="docs/screenshots/controls.png" alt="Controls tab"/><br/><b>Controls</b> — master volume, brightness (laptop panels and DDC/CI monitors), per-app mixer.</td>
</tr>
<tr>
<td><img src="docs/screenshots/command-bar.png" alt="Command bar"/><br/><b>Command bar</b> — maths, unit and currency conversion, timers, launching apps.</td>
<td><img src="docs/screenshots/settings.png" alt="Settings"/><br/><b>Settings</b> — its own window (gear icon or tray menu): choose which tabs and Home widgets exist, how long alerts stay, island style, Discord / Spotify links, updates.</td>
</tr>
</table>

- **Collapsed island** shows what matters: the song title or the **current lyric line** (the island resizes to fit each line, in sync with the slide), timer countdowns, clock, battery, privacy dots when a mic or camera is in use.
- **Your own lyrics**: drop an `Artist - Title.lrc` file into `%LOCALAPPDATA%\Islet\lyrics` and it overrides every online source for that song.
- **Live lyrics** are fetched from [lrclib](https://lrclib.net) with fallbacks (fuzzy matching, then NetEase Music) and cached locally. Lyrics are opt-in (button on the Music tab) and the choice is remembered. A karaoke edge lights each word as it's sung.
- **Peeks and HUDs:** volume, brightness, Caps Lock, keyboard layout, charger plugged/unplugged, low battery, audio device switched, finished downloads (with *Open*), copied screenshots (with *Save*), USB / Bluetooth / Wi-Fi / VPN changes, water and task reminders.
- **Tabs:** Home (search, now playing, week strip, gauges, quick launch), Music, Tasks (natural times like `Gym 7pm`), Focus (Pomodoro, timer, stopwatch with laps), Water, Shelf & Clipboard (drag files in and out), Controls, Settings.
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
| `next` / `agenda`, `join` | next event from `%LOCALAPPDATA%\Islet\calendar.ics` (or a path in `calendar_path.txt`); `join` opens its Teams/Zoom/Meet link; a peek appears 5 min before |
| `weather colombo` | current weather for the city you type (Open-Meteo; only the city name is sent) |
| `open notepad`, `open github.com` | launches a pinned app, alias, site or path |
| `? anything` | forces a web search |

</details>

## Install

1. Download `islet.exe`, or the portable zip `islet-portable-x64.zip` (extract anywhere and run; settings stay in the `data` folder beside it, delete `portable.txt` to use AppData) from **[Releases](https://github.com/Upr1s1ng/islet/releases)**.
2. Run it. Islet sits at the top of the screen; right-click the island or the tray icon for *Start with Windows* and *Quit*.

**Updating.** After the first install Islet updates itself: *Settings → Updates* checks the latest GitHub Release (automatically every 12 h unless you turn *Auto-check* off) and **Install & restart** downloads `islet.exe`, verifies it against the release's `SHA256SUMS.txt`, swaps it in and relaunches. Nothing installs without your click. Store (MSIX) installs update through the Store.

**Windows SmartScreen / Smart App Control.** Builds are not signed with a paid certificate unless the release says so. If Windows shows *"Windows protected your PC"* click **More info → Run anyway**. If *Smart App Control* is **On**, Windows blocks every unsigned program: either build it yourself (below) or turn that feature off. You can verify a download came from this repository's CI with `gh attestation verify islet.exe --owner Upr1s1ng`. Details: [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md).

**Build it locally with nothing installed:** download [`build-local.cmd`](build-local.cmd) (or clone the repo) and double-click it. It fetches a private Rust toolchain and linker into a `build-tools` folder, builds, and leaves `islet.exe` beside it. Smart App Control can still block the downloaded compiler tools; if so, only turning that feature off helps.

## Optional setup

Everything works out of the box except two optional links, which need a free app of **your own** (Discord and Spotify both require one for remote control, and a shared app would hit their per-app limits). Each is a one-time, five-minute job, and nothing leaves your PC except calls to Discord / Spotify themselves.

### Link Discord (mute, deafen, call info, per-person volume)

<img src="docs/screenshots/discord.png" alt="Discord tab" width="560"/>

Once linked, the **Discord** tab shows the voice channel you are in, who is in it, lets you **Mute / Deafen / Leave**, move your own **Mic** and **Speakers** sliders, and set **each person's volume** (and mute them) just for you. It talks to the Discord desktop app over its local RPC pipe, so every control is the real Discord one and the state shown is Discord's own.

**1. Create the Discord application**

1. Open the [Discord Developer Portal](https://discord.com/developers/applications) and sign in.
2. Click **New Application**, name it `Islet`, accept the terms, **Create**.
3. In the left menu open **OAuth2**.
4. Under **Redirects** click **Add Redirect**, type exactly `http://localhost` and press **Save Changes**.
5. On the same page copy the **Client ID** (a long number, 17+ digits).
6. Click **Reset Secret**, confirm, and copy the **Client Secret** (shown only once).

**2. Give the IDs to Islet**

1. In Islet open **Settings** (gear icon, or right-click the tray icon > Settings; it opens as its own window), find the **Discord** row and press **Connect**. Islet creates `%LOCALAPPDATA%\Islet\discord.json` and opens it in Notepad (plus the developer portal).
2. Paste the two values between the quotes and save:
   ```json
   { "client_id": "123456789012345678", "client_secret": "your-secret-here" }
   ```
3. Keep the Discord **desktop app** running. Within a couple of seconds Discord shows an **Authorize** popup: click it (once).
4. Open Islet's **Discord** tab. Done. The Settings row now says **Linked**; **Unlink** removes the saved token and IDs.

Only you (the app's owner) can authorize it, which is exactly what you want. Discord only grants these voice scopes to the app owner or to people added under *App Testers* in the portal, which is why a shared app cannot work for everyone.

Troubleshooting:

| Symptom | Fix |
| --- | --- |
| Row says *Redirect mismatch* | The redirect must be exactly `http://localhost` (OAuth2 > Redirects), saved. |
| *Invalid Client ID* | You pasted the secret or a wrong number: the Client ID is the long number on the OAuth2 page. |
| No Authorize popup | Use the Discord **desktop** app (not the browser) and make sure it is running; wait a few seconds. |
| Tab shows *Not in a call* while you are in one | Join/rejoin the channel once after linking; it refreshes every second or so. |
| Per-person sliders do nothing | They affect only what you hear, and need the link above to be authorized with the voice scopes (press **Unlink** then redo step 2.3). |

The secret and token stay in `%LOCALAPPDATA%\Islet`. The Home tab can show a small mute/deafen card too (**Settings > Discord controls on Home**).

### Link Spotify (the real in-app volume slider)

Windows only exposes Spotify's *mixer* volume, which is not the slider inside the Spotify app. To read and move the in-app slider Islet uses the Spotify Web API. This needs **Spotify Premium** (Spotify only allows remote volume control for Premium accounts, and new developer apps require it too).

**1. Create the Spotify app**

1. Open the [Spotify Developer Dashboard](https://developer.spotify.com/dashboard) and log in with the account you listen with.
2. Click **Create app**.
3. **App name** and **App description**: anything (e.g. `Islet`).
4. **Redirect URIs**: add exactly `http://127.0.0.1:43821/callback` and click **Add** (Islet copies this for you in step 2 below).
5. Under *Which API/SDKs are you planning to use?* tick **Web API**, accept the terms, **Save**.
6. Open the app, then **Settings**, and copy the **Client ID**. (No secret is needed: Islet uses the PKCE flow.)

**2. Link it in Islet**

1. Open **Settings > Spotify volume** and press **Connect**. The first press opens the dashboard and copies the redirect URI to your clipboard.
2. After creating the app, **copy the Client ID** and press **Connect** again. Islet reads it from the clipboard.
3. A browser tab opens: click **Agree**. The row says **Linked**.
4. Play something in Spotify: the Music tab slider now shows and drives Spotify's in-app volume. Other players keep using the Windows mixer slider.
5. The same link adds **shuffle, repeat (off / playlist / track), like** and a **playlist drawer** (list icon next to the lyrics button): click a playlist to play it, click its pin to keep it at the top. If you linked before v0.1.16, press **Connect** again once to grant the playlist/library permissions.

Troubleshooting: *Port 43821 is busy* means another program holds that port (close it and retry); *INVALID_CLIENT / redirect* means the redirect URI in the dashboard is not exactly the one above. **Unlink** removes the saved Client ID and tokens (`%LOCALAPPDATA%\Islet\spotify*.json`).

Without linking, the Music slider changes the Windows mixer volume of Spotify; set Spotify's own slider to maximum once (focus Spotify, `Ctrl+Shift+Up`) for exact 0-100 behaviour.

### Games

By default Islet hides itself while a fullscreen app (a game, a video, a presentation) is in front and comes straight back when you switch away, so it can never get in the way of alt-tabbing. Turn that off with **Settings > Hide in fullscreen apps** if you want the island over borderless-window games. Islet never takes keyboard focus either way.

## Customise everything

- **Reorder the header tabs** by dragging one sideways; the order is remembered.
- **Mute / deafen badge**: while you are muted or deafened in a Discord call, a small red mic or headset icon appears just left of the island (**Settings > Mute / deafen badge by island** to turn it off).

Settings → **Show tabs** hides any tab. **Home shows** toggles each Home widget (clock, week strip, task / water / focus gauges, quick launch, player), and the Home layout re-flows to fill the space. **Alerts stay** sets how long banners linger. **Style** switches between Notch (attached to the top edge), floating Pill and Minimal. **Idle ring** picks the small progress dial beside the idle clock (water, tasks or off). Everything is saved to `%LOCALAPPDATA%\Islet\config.json`.

## Controls & Shortcuts

| Action | Trigger |
| --- | --- |
| Expand / collapse | Hover the island (or click if *Open on hover* is off), `Ctrl+Alt+N` |
| Hide / show | `Ctrl+Alt+D` |
| Web search / command bar | `Ctrl+Alt+Space` |
| Previous / next tab | `Ctrl+Alt+Left` / `Ctrl+Alt+Right` (opens the island if closed) |
| Volume | Scroll over the collapsed island |
| Switch tabs | Scroll over the tab bar |
| Play / pause | Middle-click the island |
| Shelf | Drag files over the island; drag them back out |
| Menu | Right-click the island or tray icon |

## Build from source

Requires Rust (stable, MSVC toolchain) on Windows 10/11.

```powershell
git clone https://github.com/Upr1s1ng/islet
cd islet
cargo build --release
.\target\release\islet.exe
```

- `cargo test` runs the unit tests (parsers, command bar, lyrics, state machine).
- `islet.exe --snapshot <folder>` renders every UI state to PNG **without showing a window**, which is how the screenshots above are made and the easiest way to work on the UI.
- Live probes for hardware (Discord, brightness events, lyrics sources) are `#[ignore]`d tests: `cargo test <name> -- --ignored --nocapture`.

Source layout: `src/os` (window, Direct2D, drag and drop), `src/ui` (shell drawing, icons), `src/modules` (media, lyrics, audio, brightness, Discord, devices, tasks, timers…), `src/state.rs` (state machine and springs), `src/config.rs`.

## Privacy & network use

Islet has no telemetry and no account. It makes these requests, only when the feature is used:

| Feature | Host | What is sent |
| --- | --- | --- |
| Lyrics | `lrclib.net`, `music.163.com` | track title, artist, album, duration |
| Update check | `api.github.com`, `github.com` | nothing but the request itself (latest release of this repo) |
| Currency conversion | `api.frankfurter.dev` | the currency codes you typed |
| Weather (`weather <city>`) | `open-meteo.com` | the city you typed |
| Discord control | `discord.com` (token exchange), local pipe | your own app's client id/secret |
| Spotify volume | `accounts.spotify.com`, `api.spotify.com` | your own app's client id, PKCE tokens |

Clipboard history skips password managers, files on the shelf are links (never copied), and the island can be hidden from screen capture.

## Code signing policy

Release binaries are signed with a certificate provided by the [SignPath Foundation](https://signpath.org/), using [SignPath.io](https://signpath.io/) (once the project is approved; until then releases are unsigned).

- **Builds:** signed `islet.exe` is produced only by the GitHub Actions workflow in this repository from the tagged source.
- **Roles:** the maintainer ([Upr1s1ng](https://github.com/Upr1s1ng)) is committer, reviewer and approver.
- **Privacy:** see [Privacy & network use](#privacy--network-use). Islet sends nothing anywhere except the optional features you enable.

## Contributing

Issues and pull requests are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md). Contributions written with AI help are fine; please say so in the PR and make sure you understand and have tested what you submit.

## AI disclosure

This repository is **created and maintained with AI assistance**. Islet was built in collaboration with Anthropic's **Claude** (via Claude Code): Claude wrote most of the Rust, the tests, the CI and these docs under the direction of the project owner, who chose the features, reviews the results and runs the app daily. Commits made by the agent carry a `Co-Authored-By: Claude` trailer. AI-written code can contain mistakes, so treat it like any open-source code: review before trusting, especially anything touching your system (audio, brightness, network, clipboard).

## License

[MIT](LICENSE). Not affiliated with Apple, Discord, Spotify or Microsoft; names are used only to describe compatibility.

## Live Activities (push peeks from scripts)

While Islet runs, other programs can show a peek on the island:

```powershell
islet.exe --notify "Build finished" "all tests green"
islet.exe --progress 40 "Exporting video"
```

These write one line to the local pipe `\\.\pipe\islet` (current user only, no remote clients), so any tool can do the same: `notify <title>|<subtitle>` or `progress <0-100> <label>`.
