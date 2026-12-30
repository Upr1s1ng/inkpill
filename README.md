<p align="center"><img src="assets/icon.png" width="96" alt=""/></p>
<h1 align="center">Inkpill</h1>
<p align="center">A small island for the top of your Windows screen.<br/>It shows what's playing and what just happened, and opens when you point at it.</p>
<p align="center">
  <a href="https://inkpill.pages.dev/"><b>Try it in your browser</b></a> &nbsp;&nbsp;
  <a href="https://github.com/Upr1s1ng/inkpill/releases/latest"><b>Download</b></a> &nbsp;&nbsp;
  <a href="https://inkpill.pages.dev/docs/"><b>Docs</b></a>
</p>
<p align="center">
  <a href="https://github.com/Upr1s1ng/inkpill/releases/latest"><img src="https://img.shields.io/github/v/release/Upr1s1ng/inkpill?label=release&color=24343f" alt="Latest release"/></a>
  <img src="https://img.shields.io/badge/Windows-10%20and%2011-24343f" alt="Windows 10 and 11"/>
  <a href="https://github.com/Upr1s1ng/inkpill/actions/workflows/ci.yml"><img src="https://github.com/Upr1s1ng/inkpill/actions/workflows/ci.yml/badge.svg" alt="Tests"/></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-24343f" alt="MIT license"/></a>
</p>

<a href="https://inkpill.pages.dev/"><img src="docs/hero.jpg" alt="Inkpill at the top edge of a screen at dusk, showing a line of a song with a tea timer in a small bubble beside it"/></a>

Inkpill is one file of about 2 MB, written in Rust and drawn with Direct2D. There is no Electron, no web view, no account and no telemetry. With a song and its lyrics playing it takes about 3 % of one processor core and 20 MB of memory while closed ([all the numbers](docs/PERFORMANCE.md), including what it costs while open).

## What it does

![A song with lyrics, the open island, the command bar and a question from a script](docs/demo.gif)

- **Music:** the title or the words as they're sung, seek, and a volume slider for the player alone
- **Alerts:** volume, brightness, charger, headphones and their battery, downloads, screenshots, and Windows notifications if you turn them on, with a button to copy security codes
- **Command bar:** sums, units, currencies, timers, apps, files and open windows, from `Ctrl+Alt+Space` ([everything you can type](docs/COMMANDS.md))
- **Your day:** calendar with a *Join* button, tasks like `Gym 7pm`, focus rounds, timers and water
- **Shelf and clipboard:** park files, zip or convert them, and paste what you copied earlier
- **Controls:** a slider for every app, sound output, microphone, Wi-Fi, Bluetooth, dark mode, keep awake
- **Calls:** see who is talking on Discord, mute, leave, or turn one person down
- **Coding agents and scripts:** answer Claude Code, Codex or your own script from the island

It hides when a game goes fullscreen, never takes the keyboard from it, and lets clicks through to whatever it covers. [Every feature](docs/FEATURES.md) has the full list, and [Inkpill and similar apps](docs/COMPARISON.md) says where others do more.

<table>
<tr>
<td width="50%"><img src="docs/screenshots/music.png" alt="Music tab"/><br/><b>Music</b> with karaoke lyrics</td>
<td width="50%"><img src="docs/screenshots/command-bar.png" alt="Command bar"/><br/><b>Command bar</b> working something out</td>
</tr>
<tr>
<td><img src="docs/screenshots/controls.png" alt="Controls tab"/><br/><b>Controls</b> for every app that makes noise</td>
<td><img src="docs/screenshots/settings.png" alt="Settings window"/><br/><b>Settings</b> to turn anything off or move it</td>
</tr>
</table>

## Install

1. Download `inkpill.exe`, or the portable zip `inkpill-portable-x64.zip` (extract anywhere and run; settings stay in the `data` folder beside it, delete `portable.txt` to use AppData) from **[Releases](https://github.com/Upr1s1ng/inkpill/releases)**.
2. Run it. Three short steps ask how the island should look, what it shows while closed and which extras you want; skip any of them. Inkpill sits at the top of the screen; right-click the island or the tray icon for *Start with Windows* and *Quit*.

**With Scoop:** `scoop bucket add inkpill https://github.com/Upr1s1ng/inkpill`, then `scoop install inkpill/inkpill`. `scoop update inkpill` updates it.

**Updating.** After the first install Inkpill updates itself: *Settings → Updates* checks the latest GitHub Release (automatically every 12 h unless you turn *Auto-check* off) and **Install & restart** downloads `inkpill.exe`, verifies it against the release's `SHA256SUMS.txt`, swaps it in and relaunches. Nothing installs without your click. Store (MSIX) installs update through the Store.

**Windows SmartScreen / Smart App Control.** Builds are not signed with a paid certificate unless the release says so. If Windows shows *"Windows protected your PC"* click **More info → Run anyway**. If *Smart App Control* is **On**, Windows blocks every unsigned program: either build it yourself (below) or turn that feature off. You can verify a download came from this repository's CI with `gh attestation verify inkpill.exe --owner Upr1s1ng`. Details: [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md).

**Build it locally with nothing installed:** download [`build-local.cmd`](build-local.cmd) (or clone the repo) and double-click it. It fetches a private Rust toolchain and linker into a `build-tools` folder, builds, and leaves `inkpill.exe` beside it. Smart App Control can still block the downloaded compiler tools; if so, only turning that feature off helps.

## Set it up your way

Everything works out of the box except the parts that need a link of your own:

| Guide | What you get |
| --- | --- |
| [Link Discord](docs/SETUP.md#link-discord) | Who is in the call, mute, leave, volume for each person |
| [Link Spotify](docs/SETUP.md#link-spotify) | Spotify's own volume, shuffle, repeat, like, playlists and queue |
| [Connect an AI agent](docs/SETUP.md#connect-an-ai-agent) | Allow or deny what Claude Code or Codex asks for |
| [Customise](docs/CUSTOMISE.md) | Tabs, Home cards, style, movement, games |
| [Scripting](docs/SCRIPTING.md) | Send alerts, progress and questions to the island |
| [Troubleshooting](docs/TROUBLESHOOTING.md) | When something doesn't work |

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

## Privacy

No telemetry and no account. Inkpill goes online only for features you use, such as lyrics, weather or the update check. [PRIVACY.md](PRIVACY.md) lists every request and what it sends.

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

## Code signing policy

Release binaries are signed with a certificate provided by the [SignPath Foundation](https://signpath.org/), using [SignPath.io](https://signpath.io/) (once the project is approved; until then releases are unsigned).

- **Builds:** signed `inkpill.exe` is produced only by the GitHub Actions workflow in this repository from the tagged source.
- **Roles:** the maintainer ([Upr1s1ng](https://github.com/Upr1s1ng)) is committer, reviewer and approver.
- **Privacy:** see [Privacy & network use](PRIVACY.md). Inkpill sends nothing anywhere except the optional features you enable.

## Contributing

Issues and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to build and test, and [ARCHITECTURE.md](ARCHITECTURE.md) where things are.

## License

[MIT](LICENSE). Not affiliated with Apple, Discord, Spotify or Microsoft; names are used only to describe compatibility.

<sub>AI tools were used to help build this project.</sub>
