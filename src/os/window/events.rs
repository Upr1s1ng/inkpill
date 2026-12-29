//! Timers and worker events: volume, devices, downloads, reminders, typed characters.

use super::*;

/// Shown one after another behind the welcome on the first run.
const TOUR: [(&str, &str); 3] = [
    ("Search or calculate", ", then try 20 usd to eur"),
    ("Drop files on it", "They wait on the shelf until you need them"),
    ("Make it yours", "Right-click the island for Settings"),
];

fn high_contrast_on() -> bool {
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut hc = HIGHCONTRASTW { cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    let ok = unsafe {
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, Some(&mut hc as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    ok.is_ok() && hc.dwFlags.0 & HCF_HIGHCONTRASTON.0 != 0
}

impl WindowInner {
    /// Layout / charger / battery events. Runs on the 1 s tick and straight away when Windows
    /// broadcasts a power-status change, so unplugging shows its alert without the poll delay.
    pub(super) fn poll_system_events(&mut self) {
        let cfg = self.cfg.clone();
        if let Some(ev) = self.sys_events.poll_slow() {
            let _ = match ev {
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
                SysEvent::CapsLock(_) => false,
            };
        }
    }

    pub(super) fn on_slow_timer(&mut self) {
        self.slow_ticks += 1;
        if self.phone.is_some() {
            self.watch_phone();
        }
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
            let contrast = high_contrast_on();
            if crate::state::HIGH_CONTRAST.swap(contrast, Ordering::Relaxed) != contrast {
                self.paint();
            }
            if self.cfg.theme == 2 {
                self.cfg.apply_globals();
            }
        }
        let home_stats = self.sm.active_tab == ExpandedTab::Today && self.cfg.home_hidden & (1 << 8) == 0;
        if self.sm.state == IslandState::Expanded && (self.sm.active_tab == ExpandedTab::HUD || home_stats) {
            self.stats.sample();
            self.paint();
        } else if self.game.on || self.cfg.slots.iter().any(|s| s.is_stat()) {
            self.stats.sample_light(self.game.on);
        }
        if self.slow_ticks.is_multiple_of(5) {
            self.read_calendar();
        }
        self.poll_volume();
        self.quick_slow();
        let cfg = self.cfg.clone();
        self.check_fullscreen();
        self.agents_slow();
        self.game_bar_tick();
        self.follow_taskbar();
        if self.slow_ticks.is_multiple_of(5) {
            self.top_bar = hidden_top_bar(self.mon_rect);
            self.sm.do_not_disturb = crate::modules::notifications::do_not_disturb();
        }
        if self.slow_ticks == 1 {
            crate::modules::weather::set_notify(self.hwnd.0 as isize, WM_RATES_READY);
            crate::modules::jobs::set_notify(self.hwnd.0 as isize, WM_JOB);
            crate::modules::calendar_link::start();
        }
        if self.slow_ticks.is_multiple_of(10) {
            if let Some(e) = crate::modules::agenda::due_soon(&mut self.agenda_announced) {
                let when = crate::util::meeting_when(e.start, crate::util::local_epoch_now());
                if self.sm.show_peek(PeekKind::Meeting { start: e.start, join: e.join() }, e.title.clone(), when, &cfg) {
                    self.agenda_announced.push((e.start, e.title));
                }
            }
        }
        if self.slow_ticks == 3 {
            if let Some((t, sub)) = crate::modules::updater::whats_new_once() {
                let cfg = self.cfg.clone();
                let first_run = t == crate::modules::updater::WELCOME;
                self.sm.show_peek(PeekKind::Info, t, sub, &cfg);
                if first_run {
                    let keys = crate::hotkeys::combo(&cfg, crate::hotkeys::SEARCH).text();
                    for (i, (t, s)) in TOUR.into_iter().enumerate() {
                        let s = if i == 0 { format!("{keys}{s}") } else { s.to_string() };
                        self.sm.show_peek(PeekKind::Info, t, s, &cfg);
                    }
                }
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
            self.poll_activities();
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
                            self.sm.show_peek(PeekKind::Info, label, app, &cfg);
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
        self.water.roll_day();
        let mut chime = false;
        if self.water.should_remind() {
            let sub = format!(
                "{} of {} ml today",
                self.water.state.taken_ml, self.water.state.goal_ml
            );
            self.sm.show_peek(PeekKind::Water, "Time to drink", sub, &cfg);
            self.water.snooze(45);
            chime = !self.sm.silenced(&PeekKind::Water, &cfg);
        }
        if let Some(title) = self.tasks.pop_due_reminder() {
            self.sm.show_peek(PeekKind::Task, "Reminder", title, &cfg);
            chime = true;
        }
        let was_break = self.timer.is_break;
        if self.timer.tick() {
            let (t, s) = if was_break {
                ("Break over", "Ready for the next focus round")
            } else {
                ("Focus session done", "Nice work — take a short break")
            };
            self.sm.show_peek(PeekKind::Timer, t, s, &cfg);
            chime = true;
        }
        if self.quick.tick() {
            let sub = if self.quick.label == "Timer" {
                command::fmt_words(self.quick.total_secs)
            } else {
                self.quick.label.clone()
            };
            self.sm.show_peek(PeekKind::Timer, "Timer done", sub, &cfg);
            chime = true;
        }
        if chime && cfg.chimes_enabled && self.sm.state != IslandState::Hidden {
            play_chime();
        }
        self.poll_system_events();
        // Idle: hand cold pages back to the OS so the working set stays small.
        // Pages fault back in on demand, so this is invisible to the user.
        if self.slow_ticks.is_multiple_of(20)
            && matches!(self.sm.state, IslandState::Collapsed | IslandState::Hidden)
        {
            unsafe {
                let _ = windows::Win32::System::Threading::SetProcessWorkingSetSize(
                    GetCurrentProcess(),
                    usize::MAX,
                    usize::MAX,
                );
            }
        }
        if self.sm.state == IslandState::Expanded
            && self.sm.active_tab == ExpandedTab::HUD
            && self.slow_ticks.is_multiple_of(2)
        {
            self.app_sessions = self.audio.list_app_sessions();
        }
        self.sm.update_mascot_idle(&cfg, self.stage().main.is_some());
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
                && self.sm.state != IslandState::Expanded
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
        if self.top_bar.is_some() && self.visible {
            self.follow_taskbar();
        }
        self.follow_pointer();
        self.auto_hide();
        self.game_bar_talkers();
        self.agents_fast();
        // Keep the Music tab's app-volume slider in step with Spotify's own volume.
        let mut src_changed = false;
        if self.sm.state == IslandState::Expanded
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

    /// Peeks pushed by other programs through the `\\.\pipe\inkpill` pipe.
    pub(super) fn on_live(&mut self) {
        use crate::modules::live::LiveMsg;
        let msgs = self.live.drain();
        if msgs.is_empty() {
            return;
        }
        let cfg = self.cfg.clone();
        for m in msgs {
            match m {
                LiveMsg::Notify { title, sub } => {
                    self.sm.show_peek(PeekKind::Message, title, sub, &cfg);
                }
                LiveMsg::Timer { secs, label } => {
                    self.quick
                        .start_quick(secs, if label.is_empty() { "Timer" } else { &label });
                    self.focus_mode = FocusMode::Timer;
                }
                LiveMsg::Progress { pct, label } => {
                    let label = if label.is_empty() { "In progress".to_string() } else { label };
                    if pct >= 100 {
                        self.live_info.job = None;
                        self.sm.show_peek(PeekKind::Message, "Done", label, &cfg);
                    } else {
                        self.set_job(label, format!("{pct}%"), Some(pct as f32 / 100.0));
                    }
                }
                LiveMsg::Status(text) => self.set_job(text, String::new(), None),
                LiveMsg::Clear => self.live_info.job = None,
            }
        }
        self.update_live_width();
        self.tick();
        if self.visible {
            self.paint();
        }
    }

    /// Shows or updates the script activity; its clock keeps running while the label stays.
    fn set_job(&mut self, label: String, detail: String, frac: Option<f32>) {
        let mut a = Activity::new(ActivityKind::Job, label);
        if let Some(old) = self.live_info.job.as_ref().filter(|o| o.label == a.label) {
            a.since = old.since;
        }
        (a.detail, a.frac) = (detail, frac);
        self.live_info.job = Some(a);
    }

    /// Every 2 s: calls, running downloads, Home weather and what only Settings shows.
    fn poll_activities(&mut self) {
        self.live_info.expire();
        let call = if self.cfg.on(Flag::CallTimer) {
            let apps = crate::modules::privacy::capability_apps("microphone");
            apps.iter().find_map(|a| activity::meeting_app(a))
        } else {
            None
        };
        match call {
            Some(app) if self.live_info.call.as_ref().is_some_and(|c| c.label == app) => {}
            Some(app) => self.live_info.call = Some(Activity::new(ActivityKind::Call, app.into())),
            None => self.live_info.call = None,
        }
        let running = if self.cfg.on(Flag::DownloadProgress) { self.downloads.progress() } else { None };
        self.live_info.download = running.map(|(name, bytes, rate)| {
            let since = self.live_info.download.as_ref().map(|d| d.since);
            let mut a = Activity::new(ActivityKind::Download, name);
            a.since = since.unwrap_or(a.since);
            a.detail = if rate > 1.0 {
                format!("{} · {}/s", activity::fmt_size(bytes), activity::fmt_size(rate as u64))
            } else {
                activity::fmt_size(bytes)
            };
            a
        });
        self.live_info.toast_denied = self.cfg.on(Flag::MirrorToasts) && self.toasts.denied();
        if !self.cfg.weather_city.is_empty() {
            self.live_info.weather = crate::modules::weather::current(&self.cfg.weather_city).0;
            self.warn_about_rain();
        }
        let home_open = self.sm.state == IslandState::Expanded && self.sm.active_tab == ExpandedTab::Today;
        if home_open && self.live_info.battery_health.is_none() && self.cfg.home_hidden & (1 << 8) == 0 {
            self.live_info.battery_health = crate::modules::sysstats::battery_health();
        }
        if self.settings_hwnd.is_some() && self.settings_page == 7 {
            self.live_info.log_tail = crate::log::tail(8);
            self.live_info.net = crate::modules::net::summary();
        }
    }

    /// Takes over what the calendar says now: slot, countdown, Home card and Settings.
    pub(super) fn read_calendar(&mut self) {
        use crate::modules::{agenda, calendar_link};
        let live = &mut self.live_info;
        live.calendar = calendar_link::status();
        live.next_event = if self.cfg.shows(Slot::Event) { agenda::next_text() } else { None };
        let day = agenda::day();
        let meeting = agenda::coming().map(|(title, secs)| {
            let mins = (secs + 59) / 60;
            let mut a = Activity::new(ActivityKind::Meeting, title);
            a.detail = crate::util::countdown(secs);
            a.frac = Some(secs as f32 / agenda::COMING as f32);
            (mins, a)
        });
        let text = |m: &Option<(i64, Activity)>| m.as_ref().map(|m| (m.1.label.clone(), m.1.detail.clone()));
        let changed = day != live.day || text(&meeting) != text(&live.meeting);
        (live.day, live.meeting) = (day, meeting);
        if changed {
            self.update_live_width();
            self.tick();
            if self.visible {
                self.paint();
            }
        }
    }

    /// One heads-up when rain is likely within two hours, then quiet for six.
    fn warn_about_rain(&mut self) {
        let Some(h) = self.live_info.weather.as_ref().and_then(|w| w.rain_in()) else {
            return;
        };
        let recent = self.rain_warned.is_some_and(|t| t.elapsed() < Duration::from_secs(6 * 3600));
        if !(1..=2).contains(&h) || recent || !self.cfg.on(Flag::RainAlerts) || self.sm.state != IslandState::Collapsed {
            return;
        }
        self.rain_warned = Some(Instant::now());
        let cfg = self.cfg.clone();
        let when = if h == 1 { "within the hour".to_string() } else { format!("in about {h} hours") };
        self.sm.show_peek(PeekKind::Info, "Rain soon", format!("{} · {when}", cfg.weather_city), &cfg);
    }

    /// Exchange rates or weather arrived.
    /// Finished background jobs, or new shelf previews to show.
    pub(super) fn on_jobs(&mut self) {
        use crate::modules::jobs::{self, JobDone};
        let cfg = self.cfg.clone();
        for job in jobs::drain() {
            let (title, text) = match job {
                JobDone::Translated(Some(t)) => ("Translation copied", t),
                JobDone::Translated(None) => {
                    self.sm.show_peek(PeekKind::Notice, "Couldn't translate", "The service didn't answer", &cfg);
                    continue;
                }
                JobDone::Color(c) => ("Colour copied", format!("#{c:06X}")),
                JobDone::Calendar => {
                    self.read_calendar();
                    continue;
                }
                JobDone::File(o) => {
                    self.on_file_done(o);
                    continue;
                }
                JobDone::Files(q, files) => {
                    self.on_files(&q, files);
                    continue;
                }
                JobDone::Phone(r) => {
                    self.live_info.shelf_busy = false;
                    self.live_info.shelf_note = "";
                    match r {
                        // Switched off while Windows was still being asked.
                        Ok(p) if self.cfg.on(Flag::SendToPhone) => self.phone = Some(p),
                        Ok(_) => {}
                        Err(why) => self.live_info.shelf_note = why,
                    }
                    self.watch_phone();
                    self.paint();
                    continue;
                }
                JobDone::Icons => {
                    self.refresh_search();
                    continue;
                }
                JobDone::Radios(r) => {
                    self.on_radios(r);
                    continue;
                }
            };
            self.clipboard.copy_to_clipboard(self.hwnd, &text);
            self.sm.show_peek(PeekKind::Copied, title, text, &cfg);
        }
        self.tick();
        if self.visible {
            self.paint();
        }
    }

    /// A shelf action ended: say so on the open menu, or as an alert when nobody is looking.
    /// Keeps what the shelf and the closed island say about the page for the phone up to date.
    pub(super) fn watch_phone(&mut self) {
        const LABEL: &str = "Shared with your phone";
        if !self.cfg.on(Flag::SendToPhone) {
            self.phone = None;
        }
        let now = self.phone.as_ref().and_then(|p| p.view());
        if now.is_none() {
            self.phone = None;
            if self.live_info.phone.take().is_some() {
                if self.live_info.job.as_ref().is_some_and(|j| j.label == LABEL) {
                    self.live_info.job = None;
                }
                self.update_live_width();
                self.paint();
            }
            return;
        }
        if let Some(v) = &now {
            let mut a = Activity::new(ActivityKind::Job, LABEL.into());
            a.detail = format!("{}:{:02}", v.left.as_secs() / 60, v.left.as_secs() % 60);
            a.frac = Some(v.left.as_secs_f32() / crate::modules::phone::LASTS.as_secs_f32());
            if self.live_info.job.as_ref().is_none_or(|j| j.label == LABEL) {
                self.live_info.job = Some(a);
            }
        }
        self.live_info.phone = now;
        self.update_live_width();
        if self.visible {
            self.paint();
        }
    }

    pub(super) fn stop_phone(&mut self) {
        self.phone = None;
        self.watch_phone();
    }

    fn on_file_done(&mut self, o: crate::modules::file_actions::Outcome) {
        use crate::modules::file_actions::{self, Outcome};
        self.live_info.shelf_busy = false;
        let mut kind = PeekKind::Info;
        let (note, detail) = match o {
            Outcome::Made(p) => {
                self.shelf.add_paths(std::slice::from_ref(&p));
                self.check_shelf();
                self.live_info.shelf_menu = None;
                ("Saved beside the original", p.rsplit('\\').next().unwrap_or("").to_string())
            }
            Outcome::Text(t) => {
                self.clipboard.copy_to_clipboard(self.hwnd, &t);
                kind = PeekKind::Copied;
                ("Copied", t)
            }
            Outcome::Gone(p) => {
                self.shelf.remove_path(&p);
                self.live_info.shelf_menu = None;
                ("Moved to the Recycle Bin", p.rsplit('\\').next().unwrap_or("").to_string())
            }
            Outcome::Share(p) => {
                if offscreen() {
                    return;
                }
                take_foreground(self.hwnd);
                match file_actions::share(self.hwnd, &p) {
                    Ok(()) => return,
                    Err(_) => ("Windows couldn't open Share", String::new()),
                }
            }
            Outcome::Failed(why) => {
                kind = PeekKind::Notice;
                (why, String::new())
            }
        };
        self.live_info.shelf_note = note;
        let cfg = self.cfg.clone();
        self.sm.show_peek(kind, note, detail, &cfg);
    }

    pub(super) fn on_fetched(&mut self) {
        if !self.cfg.weather_city.is_empty() {
            self.live_info.weather = crate::modules::weather::current(&self.cfg.weather_city).0;
        }
        if self.visible {
            self.paint();
        }
    }

    pub(super) fn on_display_change(&mut self) {
        self.live_info.monitors = monitor_rects().len();
        self.relayout();
        self.paint();
    }

    /// Mirrored Windows notifications.
    pub(super) fn on_toasts(&mut self) {
        let new = self.toasts.drain();
        if !self.cfg.on(Flag::MirrorToasts) {
            return;
        }
        let cfg = self.cfg.clone();
        // Somebody looking at the list sees it arrive there.
        let listed = self.sm.state == IslandState::Expanded && self.sm.active_tab == ExpandedTab::Alerts;
        for t in new {
            if !t.old && !listed {
                let text = crate::ui::shell::toast_text(&self.d2d, &cfg, &t);
                self.sm.show_peek(PeekKind::Toast(t.id), t.title.clone(), text, &cfg);
            }
            self.live_info.toasts.add(t);
        }
        if listed {
            self.live_info.toasts.unseen = false;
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
                    PeekKind::Info,
                    "Update available",
                    format!("Inkpill v{v} · open Settings to install"),
                    &cfg,
                );
            }
        }
        if w.visible {
            w.paint();
        }
    }

    pub(super) fn on_devices(&mut self) {
        for ev in self.devices.drain() {
            match ev {
                DeviceEvent::BluetoothList(list) => {
                    let low = |name: &str| list.iter().any(|d| d.name == name && d.level.is_some_and(|l| l <= bluetooth::LOW));
                    self.sm.check_device_warnings(low);
                    self.bt_devices = list;
                }
                DeviceEvent::BluetoothLevel { name, level } => self.sm.bluetooth_level(&name, level),
                ev if self.cfg.device_alerts => self.show_device_peek(&ev),
                _ => {}
            }
        }
        if self.visible {
            self.paint();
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
            DeviceEvent::Bluetooth { connected, .. } => PeekKind::Bluetooth { connected: *connected, level: None },
            DeviceEvent::BluetoothLow { level, .. } => PeekKind::DeviceLow(*level),
            DeviceEvent::Network { kind, up, .. } => PeekKind::Network {
                kind: *kind,
                up: *up,
            },
            DeviceEvent::BluetoothLevel { .. } | DeviceEvent::BluetoothList(_) => return,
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
            && self.sm.state != IslandState::Expanded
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
        match self.focused_input {
            Some(0) => self.search_changed(),
            Some(3) => self.scroll = 0,
            _ => {}
        }
        // The panel grows for the list of results.
        self.tick();
        self.paint();
    }
}
