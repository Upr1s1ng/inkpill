# How to add a peek, tab or module

## A peek (the small pop-out alert)
1. Add a variant to `PeekKind` in `src/state.rs`; give it a base duration in `peek_duration_ms` and decide whether it is `essential()` (shown during quiet hours).
2. Fire it with `self.sm.show_peek(kind, title, subtitle, &cfg)`. `show_peek` applies the quiet-hours and per-kind toggles (`device_alerts`, `power_alerts`, `reminder_alerts`, `key_alerts`).
3. Draw its badge in `draw_peek` (`src/ui/shell.rs`).
4. Add a case to `src/snapshot.rs` and look at the PNG.
5. If the event comes from a worker thread or a Win32 notification, post a `WM_APP+n` message and add it to the borrow-guard replay list in `wndproc` so it is never dropped while a menu is open.

## A tab
1. Add the variant to `ExpandedTab` (`src/state.rs`) and to `ExpandedTab::ALL` (the hidden-tab bit is the index in `ALL`, so append, never insert).
2. Give it a height in `expanded_height_for` and a draw function in `shell.rs`, dispatched from the expanded-content `match`.
3. Click targets go through `UiHitMap`; use `push_priority` for small controls drawn over bigger click areas.
4. Add snapshot cases `tab_<name>`.

## A module
Modules live in `src/modules/`. Keep them free of window state: expose pure functions (tested) plus, if needed, a worker thread that posts a message to the window. Add a config field in `src/config.rs` (field, default, load, save, `summary`) and a Settings row in the matching page of `src/ui/shell.rs`.

## Checklist
`cargo test`, `cargo clippy`, snapshot looked at, version bumped in `Cargo.toml`, `app.manifest`, `msix/AppxManifest.xml`.
