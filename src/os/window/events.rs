//! Timers and worker events: volume, devices, downloads, reminders, typed characters.

use super::*;

impl WindowInner {
    /// Layout / charger / battery events. Runs on the 1 s tick and straight away when Windows
    /// broadcasts a power-status change, so unplugging shows its alert without the poll delay.
    pub(super) fn poll_system_events(&mut self) {
        let cfg = self.cfg.clone();
        if let Some(ev) = self.sys_events.poll_slow() {
            match ev {
                SysEvent::Layout(name) => {
                    self.sm
                        .show_peek(PeekKind::Layout, "Keyboard layout", name, &cfg)
                }
                SysEvent::Charger { plugged, pct } => self.sm.show_peek(
                    PeekKind::Charging { pct, plugged },
                    if plugged { "Charging" } else { "On battery" },
                    if plugged {
                        "Power adapter connected"
                    } else {
                        "Power adapter disconnected"
                    },
                    &cfg,
                ),
                SysEvent::LowBattery(pct) => self.sm.show_peek(
                    PeekKind::LowBattery(pct),
                    "Low battery",
                    format!("{pct}% remaining — plug in soon"),
                    &cfg,
                ),
                SysEvent::FullyCharged => self.sm.show_peek(
                    PeekKind::Charging {
                        pct: 100,
                        plugged: true,
                    },
                    "Fully charged",
                    "You can unplug the charger",
                    &cfg,
                ),
                SysEvent::CapsLock(_) => {}
            }
        }
    }

    pub(super) fn on_slow_timer(&mut self) {
        self.slow_ticks += 1;
        if self.slow_ticks.is_multiple_of(3) && self.tasks.sync_from_md() {
            self.paint();
        }
        if self.slow_ticks.is_multiple_of(5) {
            let mut on = windows::core::BOOL(1);
            let ok = unsafe {
                windows::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(
                    windows::Win32::UI::WindowsAndMessaging::SPI_GETCLIENTAREAANIMATION,
                    0,
                    Some(&mut on as *mut _ as *mut _),
                    windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                )
                .is_ok()
            };
            if ok {
                crate::state::REDUCED_MOTION.store(!on.as_bool(), Ordering::Relaxed);
            }
            if self.cfg.theme == 2 {
                self.cfg.apply_globals();
            }
        }
        if self.sm.state == NotchState::Expanded && self.sm.active_tab == ExpandedTab::HUD {
            self.stats.sample();
            self.paint();
        }
        self.poll_volume();
        let cfg = self.cfg.clone();
        self.check_fullscreen();
        if self.slow_ticks.is_multiple_of(5) {
            let quiet = unsafe { SHQueryUserNotificationState() }
                .is_ok_and(|s| s == windows::Win32::UI::Shell::QUNS_QUIET_TIME);
            crate::state::FOCUS_ASSIST.store(quiet, std::sync::atomic::Ordering::Relaxed);
        }
        if self.slow_ticks == 1 {
            crate::modules::weather::set_notify(self.hwnd.0 as isize, WM_RATES_READY);
        }
        if self.slow_ticks.is_multiple_of(10) {
            if let Some((t, sub)) = crate::modules::agenda::due_soon(&mut self.agenda_announced) {
                self.sm.show_peek(PeekKind::Notice, t, sub, &cfg);
            }
        }
        if self.slow_ticks == 3 {
            if let Some((t, sub)) = crate::modules::updater::whats_new_once() {
                let cfg = self.cfg.clone();
                self.sm.show_peek(PeekKind::Notice, t, sub, &cfg);
            }
        }
        if self.slow_ticks.is_multiple_of(2) {
            if let Some(name) = self.audio.refresh_device() {
                let hp = looks_like_headphones(&name);
                if cfg.hud_enabled {
                    self.sm.show_peek(
                        PeekKind::AudioDevice(hp),
                        if hp { "Headphones" } else { "Audio output" },
                        name,
                        &cfg,
                    );
                }
                let (v, m) = self.audio.get_master_volume();
                self.master_vol = v;
                self.master_muted = m;
            }
            let sensors = sensors_in_use();
            if sensors != self.sensors {
                for (now, was, cap, label) in [
                    (
                        sensors.mic,
                        self.sensors.mic,
                        "microphone",
                        "Microphone in use",
                    ),
                    (
                        sensors.camera,
                        self.sensors.camera,
                        "webcam",
                        "Camera in use",
                    ),
                ] {
                    if now && !was && self.cfg.device_alerts {
                        if let Some(app) = crate::modules::privacy::capability_app(cap) {
                            let cfg = self.cfg.clone();
                            self.sm.show_peek(PeekKind::Notice, label, app, &cfg);
                        }
                    }
                }
                self.sensors = sensors;
                self.update_live_width();
            }
        }
        if self.visible && self.slow_ticks.is_multiple_of(5) && !self.foreground_is_fullscreen() {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
        if self.sm.state == NotchState::Collapsed && !self.missed.is_empty() {
            self.replay_missed();
        }
        self.water.roll_day();
        let mut chime = false;
        if self.water.should_remind() {
            let sub = format!(
                "{} of {} ml today",
                self.water.state.taken_ml, self.water.state.goal_ml
            );
            self.important_peek(PeekKind::Water, "Time to drink".into(), sub);
            self.water.snooze(45);
            chime = true;
        }
        if let Some(title) = self.tasks.pop_due_reminder() {
            self.important_peek(PeekKind::Task, "Reminder".into(), title);
            chime = true;
        }
        let was_break = self.timer.is_break;
        if self.timer.tick() {
            let (t, s) = if was_break {
                ("Break over", "Ready for the next focus round")
            } else {
                ("Focus session done", "Nice work — take a short break")
            };
            self.important_peek(PeekKind::Timer, t.into(), s.into());
            chime = true;
        }
        if self.quick.tick() {
            let sub = if self.quick.label == "Timer" {
                command::fmt_words(self.quick.total_secs)
            } else {
                self.quick.label.clone()
            };
            self.important_peek(PeekKind::Timer, "Timer done".into(), sub);
            chime = true;
        }
        if chime && cfg.chimes_enabled && self.sm.state != NotchState::Hidden {
            play_chime();
        }
        self.poll_system_events();
        // Idle: hand cold pages back to the OS so the working set stays small.
        // Pages fault back in on demand, so this is invisible to the user.
        if self.slow_ticks.is_multiple_of(20)
            && matches!(self.sm.state, NotchState::Collapsed | NotchState::Hidden)
        {
            unsafe {
                let _ = windows::Win32::System::Threading::SetProcessWorkingSetSize(
                    GetCurrentProcess(),
                    usize::MAX,
                    usize::MAX,
                );
            }
        }
        if self.sm.state == NotchState::Expanded
            && self.sm.active_tab == ExpandedTab::HUD
            && self.slow_ticks.is_multiple_of(2)
        {
            self.app_sessions = self.audio.list_app_sessions();
        }
        let has_live = self.media_snap.is_playing
            || live_timer(&self.timer, &self.quick).is_some()
            || self.stopwatch.running;
        self.sm.update_mascot_idle(&cfg, has_live);
        self.drain_lyrics();
        self.update_live_width();
        self.tick();
        if self.visible {
            self.paint();
        }
    }

    /// Reads the master volume and shows the HUD when it moved. Event driven (`WM_VOLUME`); the
    /// 1 s timer calls it too in case an event was lost.
    pub(super) fn poll_volume(&mut self) {
        let (v, m) = self.audio.get_master_volume();
        let changed = (v - self.master_vol).abs() > 0.004 || m != self.master_muted;
        if changed {
            self.master_vol = v;
            self.master_muted = m;
            if self.cfg.hud_enabled
                && Instant::now() >= self.vol_suppress_until
                && self.sm.state != NotchState::Expanded
            {
                let cfg = self.cfg.clone();
                self.sm
                    .show_peek(PeekKind::Volume { level: v, muted: m }, "Volume", "", &cfg);
            }
        }
        if changed {
            self.tick();
            if self.visible {
                self.paint();
            }
        }
    }

    pub(super) fn on_fast_timer(&mut self) {
        // Keep the Music tab's app-volume slider in step with Spotify's own volume.
        let mut src_changed = false;
        if self.sm.state == NotchState::Expanded
            && matches!(self.sm.active_tab, ExpandedTab::Media | ExpandedTab::Today)
            && self.media_snap.has_session
            && Instant::now() >= self.src_vol_hold
        {
            let mixer = self.audio.source_volume(&self.media_snap.source_app_id);
            let now = if self.spotify_source() {
                self.spotify.request_poll();
                match self.spotify.snapshot().volume {
                    Some(v) => {
                        if !self.spotify_synced {
                            // Spotify's own slider is the master now: leave its mixer entry at full.
                            self.spotify_synced = true;
                            self.audio
                                .set_source_volume(&self.media_snap.source_app_id, 1.0);
                        }
                        Some((v, mixer.map(|m| m.1).unwrap_or(false)))
                    }
                    None => mixer,
                }
            } else {
                mixer
            };
            if now.map(|v| ((v.0 * 100.0) as i32, v.1))
                != self.src_vol.map(|v| ((v.0 * 100.0) as i32, v.1))
            {
                self.src_vol = now;
                src_changed = true;
            }
        }
        let caps = self.sys_events.poll_fast();
        if let Some(SysEvent::CapsLock(on)) = caps {
            let cfg = self.cfg.clone();
            self.sm
                .show_peek(PeekKind::CapsLock(on), "Caps Lock", "", &cfg);
        }
        if caps.is_some() || src_changed {
            self.tick();
            if self.visible {
                self.paint();
            }
        }
    }

    /// Peeks pushed by other programs through the `\\.\pipe\islet` pipe.
    pub(super) fn on_live(&mut self) {
        use crate::modules::live::LiveMsg;
        let msgs = self.live.drain();
        if msgs.is_empty() {
            return;
        }
        let cfg = self.cfg.clone();
        for m in msgs.into_iter().rev().take(1) {
            match m {
                LiveMsg::Notify { title, sub } => {
                    self.sm.show_peek(PeekKind::Notice, title, sub, &cfg)
                }
                LiveMsg::Timer { secs, label } => {
                    self.quick
                        .start_quick(secs, if label.is_empty() { "Timer" } else { &label });
                    self.focus_mode = FocusMode::Timer;
                    self.update_live_width();
                }
                LiveMsg::Progress { pct, label } => {
                    let sub = if label.is_empty() {
                        format!("{pct}%")
                    } else {
                        format!("{pct}% · {label}")
                    };
                    self.sm.show_peek(
                        PeekKind::Download,
                        if pct >= 100 { "Done" } else { "In progress" },
                        sub,
                        &cfg,
                    );
                }
            }
        }
        self.tick();
        if self.visible {
            self.paint();
        }
    }

    pub(super) fn on_downloads(&mut self) {
        let done = self.downloads.drain();
        if done.is_empty() || !self.cfg.download_alerts {
            return;
        }
        let paths: Vec<String> = done
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        self.shelf.add_paths(&paths);
        let name = done
            .last()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let subtitle = if done.len() > 1 {
            format!("{name} and {} more", done.len() - 1)
        } else {
            name
        };
        self.last_download = paths.last().cloned();
        let cfg = self.cfg.clone();
        self.sm
            .show_peek(PeekKind::Download, "Download complete", subtitle, &cfg);
        self.tick();
        if self.visible {
            self.paint();
        }
    }

    /// Bluetooth / network events from the watcher threads.
    /// A new release was found: peek once per version, and refresh Settings.
    pub(super) fn on_update_state(&mut self) {
        let w = self;
        if let UpStatus::Available(v) = w.updater.snapshot().status {
            if w.update_announced != v {
                w.update_announced = v.clone();
                let cfg = w.cfg.clone();
                w.sm.show_peek(
                    PeekKind::Download,
                    "Update available",
                    format!("Islet v{v} · open Settings to install"),
                    &cfg,
                );
            }
        }
        if w.visible {
            w.paint();
        }
    }

    pub(super) fn on_devices(&mut self) {
        let events = self.devices.drain();
        // Drain even when alerts are off so the queue never grows.
        if !self.cfg.device_alerts {
            return;
        }
        for ev in events {
            self.show_device_peek(&ev);
        }
    }

    /// A USB arrival/removal from `WM_DEVICECHANGE`. Composite devices announce several
    /// interfaces, so the same event repeated within a couple of seconds is shown once.
    pub(super) fn on_usb_event(&mut self, ev: DeviceEvent) {
        if !self.cfg.device_alerts {
            return;
        }
        let now = Instant::now();
        if let Some((last, at)) = &self.last_usb {
            if *last == ev && now.duration_since(*at) < Duration::from_secs(2) {
                return;
            }
        }
        self.last_usb = Some((ev.clone(), now));
        self.show_device_peek(&ev);
    }

    pub(super) fn show_device_peek(&mut self, ev: &DeviceEvent) {
        let kind = match ev {
            DeviceEvent::Usb { connected, .. } => PeekKind::Usb(*connected),
            DeviceEvent::Bluetooth { connected, .. } => PeekKind::Bluetooth(*connected),
            DeviceEvent::Network { kind, up, .. } => PeekKind::Network {
                kind: *kind,
                up: *up,
            },
        };
        let (title, subtitle) = ev.text();
        let cfg = self.cfg.clone();
        self.sm.show_peek(kind, title, subtitle, &cfg);
        self.tick();
        if self.visible {
            self.paint();
        }
    }

    pub(super) fn on_brightness_update(&mut self) {
        let Some(st) = self.brightness.latest() else {
            return;
        };
        let moved = (st.level - self.bright_state.level).abs() > 0.009;
        let external = Instant::now() >= self.bright_suppress_until;
        if external {
            self.bright_state = st;
        } else {
            self.bright_state.supported = st.supported;
        }
        if self.bright_seen
            && moved
            && external
            && st.supported
            && self.cfg.hud_enabled
            && self.sm.state != NotchState::Expanded
        {
            let cfg = self.cfg.clone();
            self.sm
                .show_peek(PeekKind::Brightness(st.level), "Brightness", "", &cfg);
            self.tick();
        }
        self.bright_seen = true;
        if self.visible {
            self.paint();
        }
    }

    pub(super) fn on_char(&mut self, code: u16) {
        // Reassemble UTF-16 surrogate pairs (emoji etc.).
        let ch = if (0xD800..0xDC00).contains(&code) {
            self.pending_surrogate = Some(code);
            return;
        } else if (0xDC00..0xE000).contains(&code) {
            match self.pending_surrogate.take() {
                Some(hi) => char::decode_utf16([hi, code]).next().and_then(Result::ok),
                None => None,
            }
        } else {
            char::from_u32(code as u32)
        };
        let Some(ch) = ch else {
            return;
        };
        let hwnd = self.hwnd;
        match ch {
            '\u{8}' => {
                if let Some(s) = self.active_input_mut() {
                    s.pop();
                }
            }
            '\u{7f}' => {
                // Ctrl+Backspace: delete the previous word.
                if let Some(s) = self.active_input_mut() {
                    let trimmed = s.trim_end().len();
                    s.truncate(trimmed);
                    let cut = s.rfind(' ').map(|i| i + 1).unwrap_or(0);
                    s.truncate(cut);
                }
            }
            '\u{16}' => {
                if let Some(t) = read_clipboard_text(hwnd) {
                    let clean: String = t
                        .chars()
                        .map(|c| if c.is_control() { ' ' } else { c })
                        .collect();
                    if let Some(s) = self.active_input_mut() {
                        s.push_str(clean.trim_end());
                    }
                }
            }
            c if !c.is_control() => {
                if let Some(s) = self.active_input_mut() {
                    if s.chars().count() < 300 {
                        s.push(c);
                    }
                }
            }
            _ => return,
        }
        self.paint();
    }
}
