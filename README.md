# Notch — Dynamic Island for Windows 10/11

A **Pure Rust + GPU Direct2D** Dynamic Island / Notch overlay for Windows 10 & 11 inspired by **Nusa**, **NotchX**, and macOS Dynamic Island — built with zero Electron, zero WebView2, and zero background polling when idle.

---

## Highlights

- **Pure Rust + Direct2D + DirectWrite + WIC** (`windows` crate only — no Chromium, no WebView2, no Node.js). ~16 MB private memory.
- **Event-driven:** redraws only while something animates; a 1 ms timer resolution is held only during spring transitions.
- **Styles:** Top-Edge notch (default, flush with inverted "ears"), Floating Pill, and a Minimal bezel bar.
- **Live activities on the collapsed island:**
  - Now Playing with album art and an equalizer, plus a **live lyric ticker** that slides each synced line in as it's sung.
  - Countdown ring for the Focus timer or a quick timer (whichever ends first), or a **stopwatch** (ring sweeps once a minute).
  - The lyric line, seek bar and glow pick up the **album-art colour**, cross-fading when the track changes.
  - Clock, battery, mascot eyes, and a water/tasks progress ring when idle.
  - **Privacy dots:** orange while any app uses the microphone, green for the camera.
- **Peeks & HUDs:** volume, brightness, Caps Lock, keyboard layout, charger plugged/unplugged, low battery, **audio device switched** (e.g. headphones connected), **download complete** (with Open), **image copied** (Win+Shift+S snips get a thumbnail and a Save button that drops the PNG on the shelf), new track, water and task reminders, Pomodoro phase changes, and **device alerts**: USB plugged/unplugged, Bluetooth connected/disconnected, and Wi-Fi / Ethernet / VPN connect or drop (toggle in Settings).
- **Expanded panel (hover or click):**
  1. **Home:** search box that is also a **command bar** (see below), now playing, week strip with your next task, quick-launch apps.
  2. **Music:** SMTC controls, source switcher, drag-to-seek scrubber, click-to-seek synced lyrics from `lrclib.net` (cached locally).
  3. **Tasks:** quick add with natural times — `Call Alex at 15:30`, `Gym 7pm`, `Stretch in 20m` — filters and reminder peeks.
  4. **Focus:** three modes. **Focus** is the Pomodoro with rounds, presets and ±5 min. **Timer** is a one-shot countdown (1 m … 1 h presets, ±1 min). **Stopwatch** has laps with the fastest and slowest highlighted. The Pomodoro, timer and stopwatch run independently.
  5. **Water:** daily goal, quick sips, reminders only during your active hours.
  6. **Shelf & Clipboard:** **drag files over the island to open the shelf**, drop to keep them (links only, nothing is copied), and **drag them back out** into Explorer, mail or chat apps; finished downloads land here automatically; clipboard history that skips password managers.
  7. **Controls:** master volume, brightness (WMI for laptop panels, DDC/CI for monitors), per-app mixer, Discord mute/deafen.
  8. **Settings:** style, hover/click to open, HUDs, track peeks, sounds, mascot, autostart, capture privacy.
- **Gaming-safe:** hides over fullscreen games and videos (checked at startup, on every window switch and once a second), never steals focus (`WS_EX_NOACTIVATE`; focus is taken only while you type in a text box), and clicks outside the island pass straight through.
- **Hide from capture:** optional `WDA_EXCLUDEFROMCAPTURE` keeps the island out of OBS, Discord, Zoom and Teams.

### Command bar

Type in the Home search box and the answer shows underneath; **Enter** acts on it. Anything else is still a web search (start with `?` to force a search).

| Type | You get |
| --- | --- |
| `12*8+3`, `2^10`, `sqrt(144)`, `15% of 80`, `100+10%` | the result, Enter copies it |
| `5 km to mi`, `72 f in c`, `2 gb to mb`, `90 min to h` | unit conversion (length, mass, volume, time, data, speed, area, temperature) |
| `20 usd to eur`, `£50 to jpy` | currency conversion (about 30 currencies) |
| `t 20m`, `timer 1h30m tea`, `t 90s` | starts a quick timer |
| `sw` | starts the stopwatch |
| `open notepad`, `open settings`, `open github.com` | launches a pinned app, a built-in alias, a site or a path |

Exchange rates come from the free [Frankfurter](https://frankfurter.dev) API (European Central Bank data). They are fetched only when you type a currency conversion, cached in `%LOCALAPPDATA%\Notch\rates.json` and refreshed after 12 hours. The request carries no data about you.

Bluetooth alerts cover classic devices (headphones, speakers, mice). Battery percentage is not shown, and Bluetooth LE devices are skipped because they reconnect constantly.

---

## Download & Installation

Download the latest build from **[GitHub Releases](https://github.com/Upr1s1ng/notch/releases)** (or the latest **[GitHub Actions](https://github.com/Upr1s1ng/notch/actions)** workflow artifacts):

- `notch-windows-x64.zip` / `notch.exe` — Portable standalone executable
- `Notch_x64.msix` — MSIX package (same packaging format used by **Nusa** for Microsoft Store distribution)
- `SHA256SUMS.txt` — SHA-256 checksums + GitHub Build Provenance Attestations

### Windows Smart App Control & SmartScreen Note
Like **Nusa** (`citoxstd.Nusa` on the Microsoft Store), Windows 11 **Smart App Control (SAC)** and **Defender SmartScreen** require binaries to be signed by a **Microsoft-trusted Code Signing CA** or distributed via the **Microsoft Store**:
- **Unsigned GitHub builds:**
  - If **Smart App Control is Off** (default on most Windows PCs), Windows SmartScreen may show *"Windows protected your PC"* — click **More info → Run anyway**, or verify the binary first using `gh attestation verify notch.exe --owner Upr1s1ng`.
  - If **Smart App Control is On**, Windows blocks *all* unsigned `.exe` files at the kernel level until the release is signed (via `WINDOWS_CERT_PFX` / Azure Trusted Signing) or installed from the Microsoft Store (`Notch_x64.msix`).
- See [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md) for the complete Microsoft Store & Authenticode signing setup.

---

## Controls & Shortcuts

| Action | Trigger |
| --- | --- |
| Expand / collapse | Hover the island (or click, if "Open on hover" is off), `Ctrl + Alt + N` |
| Hide / show the island | `Ctrl + Alt + D` |
| Web search | `Ctrl + Alt + Space` |
| Change volume | Scroll over the collapsed island |
| Switch tabs | Scroll over the tab bar |
| Adjust a slider | Drag it, or scroll over it |
| Pin open | Pin icon in the header |
| Add files to the shelf | Drag files over the island and drop |
| Menu (settings, autostart, quit) | Right-click the island or the tray icon |

---

## Building from Source

```powershell
cargo build --release
.\target\release\notch.exe
```

`launch.vbs` (or `Notch.lnk`) starts the release build without a console window. `cargo test` runs the parser unit tests, and `notch.exe --snapshot <folder>` renders every state to PNG files without showing a window (handy for UI work).

> **Note:** If Smart App Control is enabled locally, `cargo` proc-macro / `build.rs` scripts may be blocked (`os error 4551`). Push to GitHub or trigger the **Release Windows Notch** workflow to build cleanly on `windows-latest`.

---

## License

MIT License — see [LICENSE](LICENSE).
