# Notch — a Dynamic Island for Windows 10 & 11

[![Release](https://github.com/Upr1s1ng/notch/actions/workflows/release.yml/badge.svg)](https://github.com/Upr1s1ng/notch/actions/workflows/release.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078d4)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust-orange)
![AI assisted](https://img.shields.io/badge/made%20with-AI%20assistance-8a5cf6)

A small, fast, hardware-accelerated **Dynamic Island** that lives at the top of your screen: now playing with live karaoke lyrics, volume and brightness HUDs, timers, tasks, water reminders, a file shelf, a command bar and more. Written in **pure Rust** with Direct2D and DirectWrite. No Electron, no WebView, no background polling while idle, roughly **16 MB of RAM**.

![Notch home tab](docs/screenshots/home.png)

> **Made with AI.** This project was designed, written and is maintained by **Claude (Anthropic's AI coding agent) working with its human owner**, [@Upr1s1ng](https://github.com/Upr1s1ng). Most of the code, the documentation and the commit history are AI-generated and human-directed. Everything is open source: read it, test it, and file issues like with any other project. See [AI disclosure](#ai-disclosure).

---

## Contents

[Features](#features) · [Install](#install) · [Setup for optional features](#optional-setup) · [Customise](#customise-everything) · [Shortcuts](#controls--shortcuts) · [Build](#build-from-source) · [Privacy](#privacy--network-use) · [Contributing](#contributing) · [AI disclosure](#ai-disclosure)

## Features

<table>
<tr>
<td width="50%"><img src="docs/screenshots/music.png" alt="Music tab"/><br/><b>Music</b> — album art, seek, per-app volume (Spotify's own mixer slider), and karaoke lyrics that light up as they're sung.</td>
<td width="50%"><img src="docs/screenshots/controls.png" alt="Controls tab"/><br/><b>Controls</b> — master volume, brightness (laptop panels and DDC/CI monitors), per-app mixer, Discord mute/deafen.</td>
</tr>
<tr>
<td><img src="docs/screenshots/command-bar.png" alt="Command bar"/><br/><b>Command bar</b> — maths, unit and currency conversion, timers, launching apps.</td>
<td><img src="docs/screenshots/settings.png" alt="Settings"/><br/><b>Settings</b> — choose which tabs and Home widgets exist, how long alerts stay, island style.</td>
</tr>
</table>

- **Collapsed island** shows what matters: the song title or the **current lyric line** (the island resizes to fit each line, in sync with the slide), timer countdowns, clock, battery, privacy dots when a mic or camera is in use.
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
| `open notepad`, `open github.com` | launches a pinned app, alias, site or path |
| `? anything` | forces a web search |

</details>

## Install

1. Download `notch.exe` (or the zip) from **[Releases](https://github.com/Upr1s1ng/notch/releases)**.
2. Run it. Notch sits at the top of the screen; right-click the island or the tray icon for *Start with Windows* and *Quit*.

**Updating.** After the first install Notch updates itself: *Settings → Updates* checks the latest GitHub Release (automatically every 12 h unless you turn *Auto-check* off) and **Install & restart** downloads `notch.exe`, verifies it against the release's `SHA256SUMS.txt`, swaps it in and relaunches. Nothing installs without your click. Store (MSIX) installs update through the Store.

**Windows SmartScreen / Smart App Control.** Builds are not signed with a paid certificate unless the release says so. If Windows shows *"Windows protected your PC"* click **More info → Run anyway**. If *Smart App Control* is **On**, Windows blocks every unsigned program: either build it yourself (below) or turn that feature off. You can verify a download came from this repository's CI with `gh attestation verify notch.exe --owner Upr1s1ng`. Details: [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md).

## Optional setup

### Discord mute / deafen (no keybinds)

Notch talks to the Discord desktop app over its local RPC pipe, so the buttons are *real* Discord mute/deafen and always show Discord's actual state. This needs a free Discord application of your own (Discord requires one for any RPC access):

1. In Notch open **Controls** and click **Set up controls** in the Discord bar. It opens the [Discord developer portal](https://discord.com/developers/applications) and `%LOCALAPPDATA%\Notch\discord.json`.
2. In the portal: **New Application** → name it "Notch". Under **OAuth2 → Redirects** add `http://localhost` and save.
3. Copy the **Client ID**, click **Reset Secret** and copy the **Client Secret** into `discord.json`:
   ```json
   { "client_id": "123…", "client_secret": "abc…" }
   ```
4. Save the file and keep Discord running. No restart needed: Notch picks it up within a couple of seconds. Click **Authorize** in the prompt Discord shows (once).

Why your own app? Discord only allows its voice-control scopes for approved apps or for people listed as testers of the app, so a shared app can't work for everyone. Your own app is free, private to you and takes about two minutes.

Troubleshooting: the Client ID is the long number (15+ digits) on the OAuth2 page, not the secret. If the Authorize popup never appears, check that the redirect is exactly `http://localhost` and that the Discord desktop app (not the browser) is running.

The secret and token stay on your PC (`%LOCALAPPDATA%\Notch`). Nothing is sent anywhere but Discord.

To keep the Discord bar on the Home tab, switch on **Settings → Discord controls on Home**.

### Spotify's own volume slider

Windows only exposes Spotify's *mixer* volume, which is not the slider inside the Spotify app. To read and move the in-app slider, Notch uses the Spotify Web API. One-time setup (needs Spotify Premium, which Spotify requires for remote volume control):

1. In Notch open **Settings → Spotify volume** and press **Connect**. The [Spotify dashboard](https://developer.spotify.com/dashboard/create) opens and the redirect URI is copied to your clipboard.
2. Create an app (any name), paste the redirect URI `http://127.0.0.1:43821/callback`, tick **Web API**, save.
3. Open the app's **Settings**, copy the **Client ID** and press **Connect** in Notch again. It picks the ID up from the clipboard.
4. Approve in the browser tab that opens. Done: the Music tab slider now shows and drives Spotify's in-app volume.

Uses Authorization Code + PKCE, so there is no secret. The Client ID and refresh token stay in `%LOCALAPPDATA%\Notch`. **Unlink** removes both. Other players keep using the Windows mixer slider.

### Spotify's own volume
The Music tab's slider changes the **Windows mixer volume** of the playing app. Spotify also has an internal slider the OS can't see, so for exact 0–100 behaviour set Spotify's own slider to maximum once (focus Spotify, `Ctrl+Shift+Up`).

## Customise everything

Settings → **Show tabs** hides any tab. **Home shows** toggles each Home widget (clock, week strip, task / water / focus gauges, quick launch, player), and the Home layout re-flows to fill the space. **Alerts stay** sets how long banners linger. **Style** switches between Notch, floating Pill and Minimal. **Idle ring** picks the small progress dial beside the idle clock (water, tasks or off). Everything is saved to `%LOCALAPPDATA%\Notch\config.json`.

## Controls & Shortcuts

| Action | Trigger |
| --- | --- |
| Expand / collapse | Hover the island (or click if *Open on hover* is off), `Ctrl+Alt+N` |
| Hide / show | `Ctrl+Alt+D` |
| Web search / command bar | `Ctrl+Alt+Space` |
| Volume | Scroll over the collapsed island |
| Switch tabs | Scroll over the tab bar |
| Play / pause | Middle-click the island |
| Shelf | Drag files over the island; drag them back out |
| Menu | Right-click the island or tray icon |

## Build from source

Requires Rust (stable, MSVC toolchain) on Windows 10/11.

```powershell
git clone https://github.com/Upr1s1ng/notch
cd notch
cargo build --release
.\target\release\notch.exe
```

- `cargo test` runs the unit tests (parsers, command bar, lyrics, state machine).
- `notch.exe --snapshot <folder>` renders every UI state to PNG **without showing a window**, which is how the screenshots above are made and the easiest way to work on the UI.
- Live probes for hardware (Discord, brightness events, lyrics sources) are `#[ignore]`d tests: `cargo test <name> -- --ignored --nocapture`.

Source layout: `src/os` (window, Direct2D, drag and drop), `src/ui` (shell drawing, icons), `src/modules` (media, lyrics, audio, brightness, Discord, devices, tasks, timers…), `src/state.rs` (state machine and springs), `src/config.rs`.

## Privacy & network use

Notch has no telemetry and no account. It makes these requests, only when the feature is used:

| Feature | Host | What is sent |
| --- | --- | --- |
| Lyrics | `lrclib.net`, `music.163.com` | track title, artist, album, duration |
| Update check | `api.github.com`, `github.com` | nothing but the request itself (latest release of this repo) |
| Currency conversion | `api.frankfurter.dev` | the currency codes you typed |
| Discord control | `discord.com` (token exchange), local pipe | your own app's client id/secret |

Clipboard history skips password managers, files on the shelf are links (never copied), and the island can be hidden from screen capture.

## Contributing

Issues and pull requests are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md). Contributions written with AI help are fine; please say so in the PR and make sure you understand and have tested what you submit.

## AI disclosure

This repository is **created and maintained with AI assistance**. Notch was built in collaboration with Anthropic's **Claude** (via Claude Code): Claude wrote most of the Rust, the tests, the CI and these docs under the direction of the project owner, who chose the features, reviews the results and runs the app daily. Commits made by the agent carry a `Co-Authored-By: Claude` trailer. AI-written code can contain mistakes, so treat it like any open-source code: review before trusting, especially anything touching your system (audio, brightness, network, clipboard).

## License

[MIT](LICENSE). Not affiliated with Apple, Discord, Spotify or Microsoft; names are used only to describe compatibility.
