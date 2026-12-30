# How to add a peek, tab or module

## A peek (the small pop-out alert)
1. Add a variant to `PeekKind` in `src/state.rs`; give it a base duration in `peek_secs` and decide whether it is `essential()` (shown during quiet hours) and `important()` (kept while the island is open or hidden, and shown afterwards).
2. Fire it with `self.sm.show_peek(kind, title, subtitle, &cfg)`. `show_peek` applies quiet hours, *Quiet while you focus*, Do not disturb and the per-kind toggles (`device_alerts`, `power_alerts`, `reminder_alerts`, `key_alerts`).
3. Draw its badge in `draw_peek` (`src/ui/shell.rs`).
4. Add a case to `src/snapshot.rs` and look at the PNG.
5. If the event comes from a worker thread or a Win32 notification, post a `WM_APP+n` message and add it to the borrow-guard replay list in `wndproc` so it is never dropped while a menu is open.

## A tab
1. Add the variant to `ExpandedTab` (`src/state.rs`) and to `ExpandedTab::ALL` (the hidden-tab bit is the index in `ALL`, so append, never insert).
2. Give it a height in `expanded_height_for` (tabs with a list grow with it: `list_height`) and a draw function in its own file under `src/ui/shell/`, dispatched from the expanded-content `match`.
3. Click targets go through `UiHitMap`; use `push_priority` for small controls drawn over bigger click areas.
4. Add snapshot cases `tab_<name>`.

## A module
Modules live in `src/modules/`. Keep them free of window state: expose pure functions (tested) plus, if needed, a worker thread that posts a message to the window. Add a config field in `src/config.rs` (field, default, load, save, `summary`) and a Settings row in the matching page of `src/ui/shell/settings.rs`.

A one-off background job (a translation, a picked colour) does not need its own message: add a `JobDone` variant in `src/modules/jobs.rs`, call `jobs::finish` from the thread and handle it in `on_jobs`.

Network requests go through `lyrics::winhttp_*`, which also counts them for Settings > About. A new host needs a row in `PRIVACY.md` and `README.md`.

## Checklist
`cargo test`, `cargo clippy`, snapshot looked at (`INKPILL_SNAP_DPI=96` or `192` renders at another display scale), version bumped in `Cargo.toml`, `app.manifest`, `msix/AppxManifest.xml`.

## Adding a translation

Interface text is translated at the draw call (`D2dRenderer::draw_text` / `measure_text` call
`i18n::tr`). Add a row to `TABLE` in `src/i18n.rs` keyed by the exact English string; the seven
columns are es, de, fr, ja, zh, si, ta. An empty or missing entry falls back to English. Dynamic
strings (built with `format!`) are not translated. `cargo test` rejects duplicate keys.

## Command bar additions

- `sp <song>` searches Spotify and plays the top match, `queue <song>` adds it to the queue,
  `device <name>` moves playback to a device (needs a linked Spotify app).
- Put executable names (one per line, e.g. `vlc.exe`) in `%LOCALAPPDATA%\Inkpill\fullscreen_allow.txt`
  to keep the island visible while those apps are fullscreen.
- Settings > Appearance > *Lyrics script* romanizes kana and Hangul lyrics (from the next song).
