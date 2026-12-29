# Inkpill architecture

Pure Rust on the `windows` crate: Direct2D/DirectWrite drawing, Win32 window, no web views.

| Area | Files | Role |
| :-- | :-- | :-- |
| Entry | `src/main.rs` | panic hook, CLI (`--snapshot`, `--notify`, `--progress`, `--timer`), message loop |
| Window | `src/os/window.rs`, `src/os/window/*.rs` | layered non-activating topmost window, wndproc, timers, worker-message handling; standalone Settings window |
| Rendering | `src/os/d2d.rs`, `src/ui/shell.rs` (island, peeks, panel frame), `src/ui/shell/*.rs` (one file per tab plus the Settings window), `src/ui/icons.rs`, `src/ui/theme.rs` | Direct2D wrapper, all UI drawing as pure functions of `ShellData` that also fill a `UiHitMap` |
| State | `src/state.rs` | `IslandState` machine (Hidden/Collapsed/Peek/Expanded), `SpringValue` physics, `PeekKind`, `show_peek` |
| Closed island | `src/modules/slots.rs`, `src/modules/activity.rs` (`stage`), `src/ui/shell/collapsed.rs`, `src/os/window/{width,autohide,game_bar,displays}.rs` | what its three slots show, which activity takes the island and which the bubble, auto-hide, the line over games, following the pointer |
| Config | `src/config.rs`, `src/json_mini.rs` | tiny JSON reader/writer, `%LOCALAPPDATA%\Inkpill\config.json` |
| AI agents | `src/modules/{agents,agent_hook,agent_pipe,agent_setup}.rs`, `src/os/window/agents.rs`, `src/ui/shell/agent_card.rs` | `inkpill.exe --hook` (run by the agent, ends within 200 ms unless a request is on the card), the two-way pipe, the state of each session, editing the agent's settings file, the card |
| Notifications | `src/modules/{notifications,otp}.rs`, `src/ui/shell/alerts.rs`, `src/os/window/quick.rs` | mirrored toasts and their logos (own thread), the list behind the bell (memory only), finding one-time codes |
| Quick controls | `src/modules/{quick,audio}.rs`, `src/ui/shell/controls.rs`, `src/os/window/quick.rs` | radios, dark mode, keep awake, microphone mute, default sound devices |
| Search | `src/modules/{finder,lookup,winlist}.rs`, `src/os/window/find.rs`, `src/ui/shell/home.rs` | ranking (pure), installed apps, the Windows Search index and icons on their own thread |
| Calendar | `src/modules/{agenda,calendar_link,timezone}.rs` | iCalendar reader (pure), and the private link: encrypted, read every 15 minutes |
| Clipboard and shelf | `src/modules/{clipboard,shelf,file_actions,zip}.rs`, `src/os/{paste,drop}.rs` | history, pasting into the last window, zip/resize/convert/text of files |
| Send to phone | `src/modules/{phone,qr}.rs`, `docs/SEND_TO_PHONE.md` | one page for one phone; read the threat model before changing it |
| Modules | `src/modules/*` | one file per feature: media (SMTC), lyrics, Spotify/Discord, audio, brightness, downloads, devices, privacy, live (named pipe), sysstats, … |
| Snapshots | `src/snapshot.rs` | `inkpill.exe --snapshot <dir>` renders every UI state offscreen to PNG (used for visual QA and README shots) |
| Off-screen run | env `INKPILL_OFFSCREEN=1` (with `INKPILL_MULTI=1`) | runs the real app outside the visible desktop, no tray icon, no focus, own pipe `inkpill-test`; drive it with posted window messages |

## Rules that keep it stable

- **Worker threads never touch UI.** They post `WM_APP+N` messages; the wndproc drains a channel.
  While the window state is borrowed (menus, drags) a message can be missed, so each one has a
  `MISSED_*` flag replayed from `TIMER_REPLAY_ID`.
- **Never steal focus or fight a game.** `WS_EX_NOACTIVATE`; do not re-raise topmost from the foreground hook or while a fullscreen app is foreground.
- **Idle is free.** Slow/fast timers do almost nothing when collapsed; the working set is trimmed every 20 s.
- **UI is data in, actions out.** Draw functions take `&ShellData`; clicks resolve to `UiAction`, handled in `WindowInner::handle_action`.
- **Pure logic gets unit tests** (parsers, maths, due dates, LRC, version compare, quiet-hours window, …). `cargo test -- --ignored` runs live probes that need real devices or network.

## Releases

Push a `vX.Y.Z` tag: `release.yml` runs tests, builds, signs, and publishes `inkpill.exe` and `SHA256SUMS.txt`. The in-app updater reads the latest release. Bump the version in `Cargo.toml`, `app.manifest` and `msix/AppxManifest.xml`.
