//! What every click, setting and command-bar result does.

use super::*;

impl WindowInner {
    /// Pastes the clipboard into the window the user was in, as far as keys can reach it.
    pub(super) fn paste_back(&mut self, cfg: &AppConfig) {
        use crate::os::paste::{self, Target};
        let fg = unsafe { GetForegroundWindow() };
        let to = if fg == self.hwnd { self.prev_foreground } else { fg };
        let target = if offscreen() { Target::Nowhere } else { paste::look_at(to) };
        match target {
            Target::Nowhere => return,
            Target::Elevated | Target::Ready => {
                self.set_smart_focus(None);
                self.sm.collapse(cfg);
            }
        }
        if target == Target::Ready {
            paste::into(to);
        } else {
            self.sm.show_peek(PeekKind::Copied, "Copied", "That window runs as administrator: press Ctrl+V", cfg);
        }
    }

    /// Enter on a command-bar result. Shows its confirmation as a peek once the island collapses.
    pub(super) fn run_command(&mut self, cmd: Command) {
        let (kind, title, subtitle): (PeekKind, &str, String) = match cmd.kind {
            CmdKind::Calc | CmdKind::Convert => {
                // No copy text means the exchange rates are still loading: keep the box as it is.
                let Some(text) = cmd.copy.clone() else {
                    return;
                };
                self.clipboard.copy_to_clipboard(self.hwnd, &text);
                (PeekKind::Copied, "Copied", text)
            }
            CmdKind::Timer { secs, ref label } => {
                self.quick.start_quick(secs, label);
                self.focus_mode = FocusMode::Timer;
                let words = command::fmt_words(secs);
                let sub = if label.is_empty() {
                    words
                } else {
                    format!("{words} · {label}")
                };
                (PeekKind::TimerStarted, "Timer started", sub)
            }
            CmdKind::Stopwatch => {
                self.stopwatch.start();
                self.focus_mode = FocusMode::Stopwatch;
                (
                    PeekKind::TimerStarted,
                    "Stopwatch running",
                    "Open the Focus tab to lap".to_string(),
                )
            }
            CmdKind::Power(a) => {
                if a.run() {
                    (PeekKind::Info, a.label(), String::new())
                } else {
                    (PeekKind::Notice, "Couldn't run", a.label().to_string())
                }
            }
            CmdKind::Accent(rgb) => {
                self.cfg.accent_custom = rgb;
                self.handle_action(UiAction::SetAccentTheme(6));
                (PeekKind::Info, "Accent colour set", format!("#{rgb:06X}"))
            }
            CmdKind::City(ref city) => {
                self.cfg.weather_city = city.clone();
                self.live_info.weather = None;
                if city.is_empty() {
                    self.cfg.home_hidden |= 1 << 7;
                } else {
                    self.cfg.home_hidden &= !(1 << 7);
                    let _ = crate::modules::weather::current(city);
                }
                self.cfg.save();
                let t = if city.is_empty() { "Home weather is off" } else { "Weather added to Home" };
                (PeekKind::Info, t, city.clone())
            }
            CmdKind::SpotifySearch { ref query, queue } => {
                if queue {
                    self.spotify.search_queue(query);
                } else {
                    self.spotify.search_play(query);
                }
                (PeekKind::Copied, "", String::new())
            }
            CmdKind::SpotifyDevice { ref name } => {
                self.spotify.transfer_to(name);
                (PeekKind::Copied, "", String::new())
            }
            CmdKind::PickColor => {
                crate::os::pick_color::start();
                (PeekKind::Copied, "", String::new())
            }
            CmdKind::Translate { ref text, to } => {
                let text = text.clone();
                std::thread::spawn(move || {
                    let t = crate::modules::translate::translate(&text, to);
                    crate::modules::jobs::finish(crate::modules::jobs::JobDone::Translated(t));
                });
                (PeekKind::Copied, "", String::new())
            }
            CmdKind::PlayPlaylist { ref id } => {
                self.spotify.play_playlist(id);
                (PeekKind::Copied, "", String::new())
            }
            CmdKind::Focus { hwnd } => {
                if crate::modules::winlist::focus(hwnd) {
                    (PeekKind::Copied, "", String::new())
                } else {
                    (
                        PeekKind::Notice,
                        "Couldn't switch",
                        "Window is not available".to_string(),
                    )
                }
            }
            CmdKind::Open { ref target } => {
                if command::launch(target) {
                    (PeekKind::Copied, "", String::new())
                } else {
                    (PeekKind::Notice, "Couldn't open", target.clone())
                }
            }
        };
        let cfg = self.cfg.clone();
        self.search_text.clear();
        self.set_smart_focus(None);
        self.sm.collapse(&cfg);
        // A launched app is its own confirmation.
        if !title.is_empty() {
            self.sm.show_peek(kind, title, subtitle, &cfg);
        }
    }

    pub(super) fn handle_action(&mut self, act: UiAction) {
        let cfg = self.cfg.clone();
        match act {
            UiAction::ToggleExpand => {
                self.sm.toggle_expand(&cfg);
                if self.sm.state == IslandState::Expanded && self.sm.active_tab == ExpandedTab::HUD {
                    self.app_sessions = self.audio.list_app_sessions();
                }
            }
            UiAction::AgentAnswer(id, allow) => self.answer_agent(id, allow),
            UiAction::AnswerQuestion(id, i) => self.answer_question(id, i),
            UiAction::AgentOpen => {
                if !self.open_agent() && self.sm.state == IslandState::Collapsed {
                    self.sm.toggle_expand(&cfg);
                }
            }
            UiAction::AgentPreview(agent, limits) => self.preview_agent(agent, limits),
            UiAction::AgentConnect => self.connect_agent(),
            UiAction::AgentCancel => {
                self.live_info.agents.preview = None;
                self.settings_scroll = 0;
            }
            UiAction::AgentDisconnect(agent, limits) => self.disconnect_agent(agent, limits),
            UiAction::Collapse => {
                self.set_smart_focus(None);
                self.sm.pinned_open = false;
                self.sm.collapse(&cfg);
            }
            UiAction::TogglePin => self.sm.pinned_open = !self.sm.pinned_open,
            UiAction::SelectTab(ExpandedTab::Settings) => self.open_settings_window(),
            UiAction::SelectTab(tab) => {
                self.set_smart_focus(None);
                self.select_tab(tab);
            }
            UiAction::SetStyle(s) => {
                self.cfg.style = s;
                self.cfg.save();
                let cfg = self.cfg.clone();
                self.sm.apply_targets(&cfg);
            }
            UiAction::EditSlot(i) => self.live_info.slot_edit = i,
            UiAction::SetSlot(k) => {
                let place = self.live_info.slot_edit.min(2) as usize;
                self.cfg.slots[place] = Slot::ALL[k as usize % Slot::ALL.len()].0;
                self.cfg.save();
                self.read_calendar();
            }
            UiAction::SwapActivity => {
                let s = self.stage();
                self.swap_live = if self.swap_live.is_some_and(|(over, _)| s.side == Some(over)) {
                    None
                } else {
                    s.main.zip(s.side)
                };
            }
            UiAction::EditAppList(i) => {
                let (file, head) = crate::util::APP_LISTS[(i as usize).min(2)];
                let path = crate::config::app_data_dir().join(file);
                if !path.exists() {
                    let _ = std::fs::write(&path, head);
                }
                crate::modules::command::launch(&path.to_string_lossy());
            }
            UiAction::TogglePrivacy => self.toggle_privacy(),
            UiAction::ToggleHideFullscreen => {
                self.cfg.hide_in_fullscreen = !self.cfg.hide_in_fullscreen;
                self.cfg.save();
            }
            UiAction::ToggleAutostart => {
                toggle_autostart();
                self.autostart = is_autostart_enabled();
            }
            UiAction::ToggleHud => {
                self.cfg.hud_enabled = !self.cfg.hud_enabled;
                self.cfg.save();
            }
            UiAction::SaveClipImage => self.save_clipboard_image(),
            UiAction::SnoozeTask => {
                self.tasks.snooze_last(10);
                self.sm.dismiss_peek(&cfg);
            }
            UiAction::ToggleDownloadAlerts => {
                self.cfg.download_alerts = !self.cfg.download_alerts;
                self.cfg.save();
            }
            UiAction::OpenDownload | UiAction::RevealDownload => {
                if let Some(path) = self.last_download.clone() {
                    if act == UiAction::OpenDownload {
                        self.shelf.open_item(&path);
                    } else {
                        self.shelf.reveal_item(&path);
                    }
                }
                self.sm.collapse(&cfg);
            }
            UiAction::FocusInput(id) => self.set_smart_focus(Some(id)),
            UiAction::SubmitSearch => {
                let q = self.search_text.trim().to_string();
                if !q.is_empty() {
                    match command::parse(&q, &self.shortcuts.items) {
                        Some(cmd) => self.run_command(cmd),
                        None => {
                            open_google_search(command::search_query(&q));
                            self.search_text.clear();
                            self.set_smart_focus(None);
                            self.sm.collapse(&cfg);
                        }
                    }
                }
            }
            UiAction::ReportProblem => {
                // Opens a pre-filled GitHub issue in the browser; nothing is sent until the user submits it.
                let monitors = unsafe {
                    windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                        windows::Win32::UI::WindowsAndMessaging::SM_CMONITORS,
                    )
                };
                let crash =
                    std::fs::read_to_string(crate::config::app_data_dir().join("crash.log"))
                        .unwrap_or_default();
                let body = crate::util::debug_report(
                    env!("CARGO_PKG_VERSION"),
                    monitors,
                    self.dpi / 96.0,
                    &format!("{}\nNetwork: {}", self.cfg.summary(), crate::modules::net::summary().join("; ")),
                    &crash,
                );
                let url = format!(
                    "https://github.com/Upr1s1ng/inkpill/issues/new?title={}&body={}",
                    crate::modules::lyrics::url_encode("Bug: "),
                    crate::modules::lyrics::url_encode(&format!(
                        "**What happened?**\n\n\n---\n{body}"
                    ))
                );
                crate::modules::command::launch(&url);
            }
            UiAction::ResetSettings => {
                self.cfg = AppConfig::default();
                self.apply_settings();
            }
            UiAction::ResetPage(p) => {
                self.cfg.reset_page(p);
                self.apply_settings();
            }
            UiAction::SettingsGoto(page, scroll) => {
                self.live_info.find.clear();
                self.live_info.agents.preview = None;
                self.settings_page = page;
                self.settings_scroll = scroll as usize;
            }
            UiAction::OpenChangelog => {
                command::launch("https://github.com/Upr1s1ng/inkpill/releases");
            }
            UiAction::FillSearch(i) => {
                if let Some(h) = command::HINTS.get(i as usize) {
                    self.search_text = h.fill.into();
                    self.set_smart_focus(Some(0));
                    self.search_changed();
                }
            }
            UiAction::PromptCity | UiAction::PromptAccent => {
                self.select_tab(ExpandedTab::Today);
                self.search_text = if act == UiAction::PromptCity { "set city " } else { "set accent #" }.into();
                self.set_smart_focus(Some(0));
                self.search_changed();
            }
            UiAction::RaiseHomeCard(card) => {
                if let Some(i) = self.cfg.home_order.iter().position(|c| *c == card).filter(|i| *i > 0) {
                    self.cfg.home_order.swap(i, i - 1);
                    self.cfg.save();
                }
            }
            UiAction::ToggleFlag(f) => {
                let on = !self.cfg.on(f);
                self.cfg.set_flag(f, on);
                self.cfg.apply_globals();
                self.cfg.save();
                match f {
                    Flag::MirrorToasts => self.mirror_toasts(),
                    Flag::BetaUpdates => self.updater.set_beta(on),
                    Flag::MediaKeys => self.bind_hotkeys(),
                    Flag::UiSounds if on => crate::os::sounds::peek(),
                    // Fetch this song's lyrics again, now with (or without) a translation.
                    Flag::TranslateLyrics => self.last_track_key.clear(),
                    Flag::HideLine => self.sm.apply_targets(&self.cfg),
                    Flag::GameBar => self.check_fullscreen(),
                    Flag::SendToPhone => self.stop_phone(),
                    _ => {}
                }
            }
            UiAction::SetPick(p, i) => {
                self.cfg.picks[p as usize] = i.min(Pick::ALL[p as usize].2 - 1);
                self.cfg.apply_globals();
                self.cfg.save();
                match p {
                    Pick::Font => self.reload_fonts(),
                    Pick::Monitor => self.relayout(),
                    Pick::Renderer => self.reload_renderer(),
                    Pick::Opacity | Pick::Motion | Pick::AutoHide | Pick::AgentHold => {}
                }
            }
            UiAction::ToastOpen(id) | UiAction::ToastMute(id) | UiAction::ToastForget(id) => self.on_toast_click(act, id),
            UiAction::ToastsClear => self.live_info.toasts.clear(),
            UiAction::CopyCode(id) => self.copy_code(id),
            UiAction::Found(i) => self.open_found(i, &cfg),
            UiAction::FoundFolder(i) => self.show_found_folder(i, &cfg),
            UiAction::JoinEvent(id) => {
                if let Some(link) = crate::modules::agenda::link_of(id) {
                    command::launch(&link);
                    self.sm.collapse(&cfg);
                }
            }
            UiAction::CalendarSetup => {
                self.settings_page = 6;
                self.settings_scroll = 0;
                self.open_settings_window();
            }
            UiAction::CalendarPaste => {
                let text = read_clipboard_text(self.hwnd).unwrap_or_default();
                if crate::modules::calendar_link::connect(&text) {
                    self.live_info.calendar_note = "";
                    // The link opens the whole calendar: nobody should find it in the history.
                    self.clipboard.forget_text(&text);
                    self.cfg.home_hidden &= !crate::config::HOME_CALENDAR;
                    self.cfg.save();
                } else {
                    self.live_info.calendar_note = "The clipboard holds no calendar link";
                }
                self.read_calendar();
            }
            UiAction::CalendarRefresh => {
                crate::modules::calendar_link::refresh();
                self.read_calendar();
            }
            UiAction::CalendarRemove => {
                crate::modules::calendar_link::remove();
                self.read_calendar();
                if !self.live_info.day.known {
                    self.cfg.home_hidden |= crate::config::HOME_CALENDAR;
                    self.cfg.save();
                }
            }
            UiAction::WindowsAlerts => {
                command::launch("ms-settings:notifications");
            }
            UiAction::ToggleRadio(_)
            | UiAction::MicMute
            | UiAction::DarkMode
            | UiAction::QuickView(_)
            | UiAction::UseOutput(_)
            | UiAction::UseMic(_)
            | UiAction::KeepAwake(_)
            | UiAction::AwakeOff => self.quick_action(act),
            UiAction::ExportSettings => {
                self.cfg.save();
                let from = crate::config::app_data_dir().join("config.json");
                let ok =
                    Self::settings_share_path().is_some_and(|to| std::fs::copy(from, to).is_ok());
                let (t, s) = if ok {
                    ("Settings exported", "inkpill-settings.json on your Desktop")
                } else {
                    ("Export failed", "Couldn't write to the Desktop")
                };
                let kind = if ok { PeekKind::Info } else { PeekKind::Notice };
                self.sm.show_peek(kind, t, s.to_string(), &cfg);
            }
            UiAction::ImportSettings => match Self::settings_share_path().filter(|p| p.exists()) {
                Some(p) => {
                    self.cfg = AppConfig::load_from(&p);
                    self.apply_settings();
                    let cfg = self.cfg.clone();
                    self.sm.show_peek(
                        PeekKind::Info,
                        "Settings imported",
                        "from inkpill-settings.json".to_string(),
                        &cfg,
                    );
                }
                None => {
                    self.sm.show_peek(
                        PeekKind::Notice,
                        "Nothing to import",
                        "Put inkpill-settings.json on your Desktop".to_string(),
                        &cfg,
                    );
                }
            },
            UiAction::OpenLogs => {
                let dir = crate::config::app_data_dir().join("logs");
                let _ = std::fs::create_dir_all(&dir);
                crate::modules::command::launch(&dir.to_string_lossy());
            }
            UiAction::OpenDataFolder => {
                crate::modules::command::launch(&crate::config::app_data_dir().to_string_lossy());
            }
            UiAction::CopyDebugInfo => {
                let monitors = unsafe {
                    windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                        windows::Win32::UI::WindowsAndMessaging::SM_CMONITORS,
                    )
                };
                let crash =
                    std::fs::read_to_string(crate::config::app_data_dir().join("crash.log"))
                        .unwrap_or_default();
                let text = crate::util::debug_report(
                    env!("CARGO_PKG_VERSION"),
                    monitors,
                    self.dpi / 96.0,
                    &format!("{}\nNetwork: {}", self.cfg.summary(), crate::modules::net::summary().join("; ")),
                    &crash,
                );
                self.clipboard.copy_to_clipboard(self.hwnd, &text);
                let cfg = self.cfg.clone();
                self.sm.show_peek(
                    PeekKind::Copied,
                    "Debug info copied",
                    "Paste it into a GitHub issue",
                    &cfg,
                );
            }
            UiAction::TogglePowerAlerts => {
                self.cfg.power_alerts = !self.cfg.power_alerts;
                self.cfg.save();
            }
            UiAction::ToggleReminderAlerts => {
                self.cfg.reminder_alerts = !self.cfg.reminder_alerts;
                self.cfg.save();
            }
            UiAction::ToggleKeyAlerts => {
                self.cfg.key_alerts = !self.cfg.key_alerts;
                self.cfg.save();
            }
            UiAction::ToggleQuietHours => {
                self.cfg.quiet_hours = !self.cfg.quiet_hours;
                self.cfg.save();
            }
            UiAction::ToggleDeviceAlerts => {
                self.cfg.device_alerts = !self.cfg.device_alerts;
                self.cfg.save();
            }
            UiAction::SetFocusMode(m) => self.focus_mode = m,
            UiAction::QuickTimer(secs) => {
                self.quick.start_quick(secs, "Timer");
                self.focus_mode = FocusMode::Timer;
            }
            UiAction::StopwatchToggle => self.stopwatch.toggle(),
            UiAction::StopwatchLap => self.stopwatch.lap(),
            UiAction::StopwatchReset => self.stopwatch.reset(),
            UiAction::SettingsPage(i) => {
                self.live_info.find.clear();
                if i == 7 {
                    self.live_info.log_tail = crate::log::tail(8);
                    self.live_info.net = crate::modules::net::summary();
                }
                if i == 6 {
                    // It may have been changed by hand.
                    self.live_info.agents.error.clear();
                    self.start_agents();
                }
                self.live_info.agents.preview = None;
                self.settings_page = i;
                self.settings_scroll = 0;
            }
            UiAction::DiscordSetup => self.discord.open_setup(),
            UiAction::ToggleAutoUpdate => {
                self.cfg.auto_update = !self.cfg.auto_update;
                self.updater.set_auto(self.cfg.auto_update);
                self.cfg.save();
            }
            UiAction::UpdateCheck => self.updater.check(),
            UiAction::UpdateInstall => self.updater.install(),
            UiAction::SetSpeakerMode(i) => {
                self.cfg.speaker_mode = i.min(2);
                self.cfg.save();
            }
            UiAction::SetSpeakerMax(i) => {
                self.cfg.speaker_max = i.clamp(1, 6);
                self.cfg.save();
            }
            UiAction::ToggleMuteIndicator => {
                self.cfg.mute_indicator = !self.cfg.mute_indicator;
                self.cfg.save();
            }
            UiAction::ToggleHomeDiscord => {
                self.cfg.home_discord = !self.cfg.home_discord;
                self.cfg.save();
            }
            UiAction::SpShuffle => {
                // Through Windows when the player offers it, else through the Spotify link.
                if let Some(on) = self.media_snap.shuffle {
                    self.media_snap.shuffle = Some(!on);
                    self.media.send(MediaCmd::Shuffle(!on));
                } else {
                    let on = !self.spotify.snapshot().shuffle;
                    self.spotify.set_shuffle(on);
                }
            }
            UiAction::SpRepeat => {
                if let Some(m) = self.media_snap.repeat {
                    let next = (m + 1) % 3;
                    self.media_snap.repeat = Some(next);
                    self.media.send(MediaCmd::Repeat(next));
                } else {
                    self.spotify.cycle_repeat();
                }
            }
            UiAction::SpLike => self.spotify.toggle_like(),
            UiAction::SpLists => {
                self.show_lists = !self.show_lists;
                if self.show_lists {
                    self.scroll = 0;
                    self.spotify.refresh_playlists();
                }
                self.sm.expanded_h = self.want_height(self.sm.active_tab);
            }
            UiAction::SpPlay(i) => {
                let rows = crate::modules::spotify::playlist_rows(&self.spotify.snapshot());
                if let Some((p, _)) = rows.get(i) {
                    self.spotify.play_playlist(&p.id);
                }
            }
            UiAction::SpPin(i) => {
                let rows = crate::modules::spotify::playlist_rows(&self.spotify.snapshot());
                if let Some((p, _)) = rows.get(i) {
                    self.spotify.toggle_pin(p);
                }
            }
            UiAction::SpView(v) => {
                self.scroll = 0;
                self.spotify.set_view(v);
            }
            UiAction::SpTrack(i) => {
                if let Some(t) = self.spotify.snapshot().recent.get(i) {
                    self.spotify.play_track(&t.uri);
                }
            }
            UiAction::SpDevice(i) => {
                if let Some(d) = self.spotify.snapshot().devices.get(i) {
                    self.spotify.use_device(&d.id);
                }
            }
            UiAction::LyricsBig => {
                self.sm.collapse(&cfg);
                self.open_big_lyrics();
            }
            UiAction::MediaSkip(secs) => {
                let to = self.media_snap.live_position_secs() + secs as f64;
                let to = to.clamp(0.0, (self.media_snap.duration_secs - 1.0).max(0.0));
                self.media.send(MediaCmd::Seek(to));
                self.media_snap.position_secs = to;
                self.media_snap.captured_at = Instant::now();
            }
            UiAction::PinClip(i) => self.clipboard.toggle_pin(i),
            UiAction::SpAdd(i) => {
                let rows = crate::modules::spotify::playlist_rows(&self.spotify.snapshot());
                if let Some((p, _)) = rows.get(i) {
                    if self.spotify.add_current_to(&p.id) {
                        let cfg = self.cfg.clone();
                        self.sm.show_peek(PeekKind::Info, "Added to playlist", p.name.clone(), &cfg);
                    }
                }
            }
            UiAction::SpotifyDisconnect => {
                self.spotify.disconnect();
                self.src_vol = None;
                self.spotify_synced = false;
            }
            UiAction::SpotifyConnect => {
                let clip = read_clipboard_text(self.hwnd).unwrap_or_default();
                if !self.spotify.connect(&clip) {
                    // First time: the dashboard opened; hand over the redirect URI to paste there.
                    self.clipboard
                        .copy_to_clipboard(self.hwnd, crate::modules::spotify::REDIRECT_URI);
                }
            }
            UiAction::DiscordMute => self.discord.toggle_mute(),
            UiAction::DiscordDeafen => self.discord.toggle_deafen(),
            UiAction::DiscordLeave => self.discord.leave_call(),
            UiAction::LyricSync(d) => {
                let ms = (crate::modules::lyrics::lyric_lead() * 1000.0).round() as i32 + d;
                crate::modules::lyrics::set_lyric_lead_ms(ms);
                let key = self.last_track_key.clone();
                crate::modules::lyrics::save_song_offset(&key);
                self.update_live_width();
            }
            UiAction::LyricNext => {
                let s = &self.media_snap;
                self.lyrics_res = LyricsResult {
                    track_key: self.last_track_key.clone(),
                    loading: true,
                    ..Default::default()
                };
                crate::modules::lyrics::next_version(
                    s.title.clone(),
                    s.artist.clone(),
                    s.album.clone(),
                    s.duration_secs,
                    self.lyrics_tx.clone(),
                );
            }
            UiAction::DiscordUnlink => self.discord.unlink(),
            UiAction::DiscordMuteUser(i) => {
                if let Some(u) = self.discord.snapshot().users.get(i as usize) {
                    self.discord.set_user_muted(&u.id, !u.muted);
                }
            }
            UiAction::MediaTogglePlay => {
                self.media.send(MediaCmd::TogglePlay);
                // Optimistic UI; the worker confirms shortly after.
                self.media_snap.position_secs = self.media_snap.live_position_secs();
                self.media_snap.captured_at = Instant::now();
                self.media_snap.is_playing = !self.media_snap.is_playing;
            }
            UiAction::MediaNext => self.media.send(MediaCmd::Next),
            UiAction::MediaPrev => self.media.send(MediaCmd::Prev),
            UiAction::MediaCycleSource => self.media.send(MediaCmd::CycleSource),
            UiAction::ToggleSourceMute => {
                let app = self.media_snap.source_app_id.clone();
                if let Some(m) = self.audio.toggle_source_mute(&app) {
                    self.src_vol = self.src_vol.map(|(v, _)| (v, m));
                }
            }
            UiAction::SetPeekStay(ms) => {
                self.cfg.peek_duration_ms = ms;
                self.cfg.save();
            }
            UiAction::ToggleHomeItem(i) => {
                if i < crate::config::HOME_ITEMS.len() {
                    self.cfg.home_hidden ^= 1 << i;
                    self.cfg.save();
                }
            }
            UiAction::ToggleTabVisible(i) => {
                if i > 0 && i < ExpandedTab::ALL.len() {
                    self.cfg.hidden_tabs ^= 1 << i;
                    self.cfg.save();
                }
            }
            UiAction::MediaToggleLyrics => {
                // With the playlist drawer open this button switches to lyrics instead of hiding them.
                self.show_lyrics = if self.show_lists {
                    true
                } else {
                    !self.show_lyrics
                };
                self.show_lists = false;
                self.cfg.show_lyrics = self.show_lyrics;
                self.cfg.save();
                self.update_live_width();
                self.update_ambient();
            }
            UiAction::SeekLyric(ms) => {
                let secs = ms as f64 / 1000.0;
                self.media.send(MediaCmd::Seek(secs));
                self.media_snap.position_secs = secs;
                self.media_snap.captured_at = Instant::now();
            }
            UiAction::ToggleMasterMute => {
                self.master_muted = self.audio.toggle_master_mute();
                self.vol_suppress_until = Instant::now() + Duration::from_millis(600);
            }
            UiAction::ToggleAppMute(pid) => {
                if let Some(m) = self.audio.toggle_app_mute(pid) {
                    if let Some(s) = self.app_sessions.iter_mut().find(|s| s.pid == pid) {
                        s.muted = m;
                    }
                }
            }
            UiAction::SetTaskFilter(f) => {
                self.task_filter = f;
                self.scroll = 0;
            }
            UiAction::AddTask => {
                let raw = std::mem::take(&mut self.task_input);
                self.tasks.add_quick(&raw);
            }
            UiAction::ToggleTask(id) => {
                let was_done = self.tasks.items.iter().find(|t| t.id == id).map(|t| t.done);
                let due_before = self
                    .tasks
                    .items
                    .iter()
                    .find(|t| t.id == id)
                    .and_then(|t| t.due_ts);
                self.tasks.toggle_done(id);
                let now = self.tasks.items.iter().find(|t| t.id == id);
                // A completion (done now, or a repeating task rolled forward) plays the pop.
                if was_done == Some(false)
                    && now
                        .map(|t| t.done || t.due_ts != due_before)
                        .unwrap_or(false)
                {
                    self.task_pop = Some((id, Instant::now()));
                }
            }
            UiAction::DeleteTask(id) => self.tasks.delete(id),
            UiAction::ClearCompletedTasks => self.tasks.clear_completed(),
            UiAction::TimerToggle => self.countdown_mut().toggle(),
            UiAction::TimerReset => self.countdown_mut().reset(),
            UiAction::TimerPreset(secs, brk) => self
                .timer
                .set_preset(secs, if brk { "Break" } else { "Focus" }),
            UiAction::TimerAdjust(m) => self.countdown_mut().adjust_minutes(m as i64),
            UiAction::LaunchShortcut(idx) => {
                if let Some(sc) = self.shortcuts.items.get(idx) {
                    self.shortcuts.launch(&sc.target);
                    self.sm.collapse(&cfg);
                }
            }
            UiAction::RemoveShortcut(id) => self.shortcuts.remove(id),
            UiAction::AddShortcut => {
                let raw = std::mem::take(&mut self.app_input);
                self.shortcuts.pin(&raw, None);
                self.set_smart_focus(None);
            }
            UiAction::OpenShelfItem(idx) => {
                if let Some(it) = self.shelf.items.get(idx) {
                    self.shelf.open_item(&it.path);
                }
            }
            UiAction::RevealShelfItem(idx) => {
                if let Some(it) = self.shelf.items.get(idx) {
                    self.shelf.reveal_item(&it.path);
                }
            }
            UiAction::RemoveShelfItem(idx) => {
                if let Some(it) = self.shelf.items.get(idx).cloned() {
                    self.shelf.remove_path(&it.path);
                }
            }
            UiAction::ShelfMenu(idx) => {
                self.live_info.shelf_menu = self.shelf.items.get(idx).map(|i| i.path.clone());
                self.live_info.shelf_note = "";
            }
            UiAction::ShelfBack => self.live_info.shelf_menu = None,
            UiAction::ShelfDo(what) => {
                if let (Some(path), false) = (self.live_info.shelf_menu.clone(), self.live_info.shelf_busy) {
                    self.live_info.shelf_busy = true;
                    crate::modules::file_actions::start(what, vec![path]);
                }
            }
            UiAction::PhoneStart => {
                if self.cfg.on(Flag::SendToPhone) && !self.live_info.shelf_busy {
                    self.live_info.shelf_busy = true;
                    let paths: Vec<String> = match &self.live_info.shelf_menu {
                        Some(p) => vec![p.clone()],
                        None => self.shelf.items.iter().map(|i| i.path.clone()).collect(),
                    };
                    std::thread::spawn(move || {
                        crate::modules::jobs::finish(crate::modules::jobs::JobDone::Phone(crate::modules::phone::start(&paths)));
                    });
                }
            }
            UiAction::PhoneStop => self.stop_phone(),
            UiAction::ShelfZipAll => {
                if !self.live_info.shelf_busy {
                    self.live_info.shelf_busy = true;
                    let paths = self.shelf.items.iter().map(|i| i.path.clone()).filter(|p| std::path::Path::new(p).exists()).collect();
                    crate::modules::file_actions::start(crate::modules::file_actions::Action::Zip, paths);
                }
            }
            UiAction::ClearShelf => self.shelf.clear(),
            UiAction::CopyClip(idx) => {
                if let Some(c) = self.clipboard.entries.get(idx).cloned() {
                    self.clipboard.copy_entry(self.hwnd, &c);
                    if !crate::os::paste::shift_down() {
                        self.paste_back(&cfg);
                    }
                }
            }
            UiAction::RemoveClip(idx) => self.clipboard.remove(idx),
            UiAction::ClearClips => self.clipboard.clear(),
            UiAction::WaterAdd(ml) => self.water.add_drink(ml),
            UiAction::WaterUndo => self.water.remove_drink(250),
            UiAction::WaterResetDay => self.water.reset_day(),
            UiAction::WaterSnooze(mins) => self.water.snooze(mins),
            UiAction::ToggleOpenClick => {
                self.cfg.open_click = !self.cfg.open_click;
                self.cfg.save();
            }
            UiAction::ToggleStepAside => {
                self.cfg.step_aside = !self.cfg.step_aside;
                self.cfg.save();
            }
            UiAction::SetHotkeyMods(i) => {
                self.cfg.hotkey_mods = i.min(2);
                self.cfg.save();
                self.bind_hotkeys();
            }
            UiAction::RecordHotkey(i) => {
                if self.live_info.key_rec == Some(i) {
                    self.stop_recording();
                } else {
                    // Let go of them all, so their keys reach the window instead of doing something.
                    unregister_hotkeys(Some(self.hwnd));
                    self.live_info.key_rec = Some(i);
                    self.live_info.key_note = "";
                }
            }
            UiAction::Setup(step) => self.go_to_setup(step),
            UiAction::SetUiSize(i) => {
                self.cfg.ui_size = i.min(2);
                self.cfg.save();
                self.relayout();
            }
            UiAction::SetLyricSize(i) => {
                self.cfg.lyric_size = i.min(2);
                crate::state::LYRIC_SIZE
                    .store(self.cfg.lyric_size, std::sync::atomic::Ordering::Relaxed);
                self.cfg.save();
                self.relayout();
            }
            UiAction::SetTheme(i) => {
                self.cfg.theme = i.min(2);
                self.cfg.apply_globals();
                self.cfg.save();
            }
            UiAction::SetRomanize(i) => {
                self.cfg.romanize_lyrics = i == 1;
                self.cfg.apply_globals();
                self.cfg.save();
            }
            UiAction::SetLanguage(i) => {
                self.cfg.language = i.min(7);
                self.cfg.apply_globals();
                self.cfg.save();
                self.relayout();
            }
            UiAction::SetHPosition(i) => {
                self.cfg.h_position = i.min(2);
                self.cfg.save();
                self.relayout();
            }
            UiAction::SetRoundness(i) => {
                self.cfg.roundness = i.min(2);
                crate::state::ROUNDNESS
                    .store(self.cfg.roundness, std::sync::atomic::Ordering::Relaxed);
                self.cfg.save();
            }
            UiAction::SetAccentTheme(i) => {
                self.cfg.accent_theme = i.min(6);
                self.cfg.save();
                let t = self.last_media_accent;
                self.sync_accent(t);
            }
            UiAction::SetStatusRing(i) => {
                self.cfg.status_ring = i.min(2);
                self.cfg.save();
            }
            UiAction::ToggleChimes => {
                self.cfg.chimes_enabled = !self.cfg.chimes_enabled;
                self.cfg.save();
            }
            UiAction::Adjust(knob, dir) => {
                use crate::ui::shell::Knob;
                let d = dir.signum() as i64;
                let step = |v: i64, s: i64, lo: i64, hi: i64| (v + d * s).clamp(lo, hi);
                match knob {
                    Knob::HoverOpenDelay => {
                        self.cfg.hover_expand_delay_ms =
                            step(self.cfg.hover_expand_delay_ms as i64, 50, 0, 1500) as u64
                    }
                    Knob::HoverCloseDelay => {
                        self.cfg.hover_collapse_delay_ms =
                            step(self.cfg.hover_collapse_delay_ms as i64, 100, 0, 3000) as u64
                    }
                    Knob::TopMargin => {
                        self.cfg.top_margin_px =
                            step(self.cfg.top_margin_px as i64, 2, 0, 40) as f32;
                        self.relayout();
                    }
                    Knob::MascotIdle => {
                        self.cfg.mascot_idle_secs =
                            step(self.cfg.mascot_idle_secs as i64, 10, 10, 600) as u64
                    }
                    Knob::WaterGoal => {
                        let g = step(self.cfg.daily_goal_ml as i64, 250, 500, 6000) as u32;
                        self.cfg.daily_goal_ml = g;
                        self.water.state.goal_ml = g;
                        self.water.save();
                    }
                    Knob::BottleSize => {
                        self.cfg.bottle_size_ml =
                            step(self.cfg.bottle_size_ml as i64, 50, 100, 2000) as u32
                    }
                    Knob::FocusMins => {
                        self.cfg.pomodoro_focus_mins =
                            step(self.cfg.pomodoro_focus_mins as i64, 5, 5, 180) as u32;
                        self.timer.configure(
                            self.cfg.pomodoro_focus_mins,
                            self.cfg.pomodoro_short_break_mins,
                        );
                    }
                    Knob::BreakMins => {
                        self.cfg.pomodoro_short_break_mins =
                            step(self.cfg.pomodoro_short_break_mins as i64, 1, 1, 60) as u32;
                        self.timer.configure(
                            self.cfg.pomodoro_focus_mins,
                            self.cfg.pomodoro_short_break_mins,
                        );
                    }
                    Knob::QuietFrom | Knob::QuietTo => {
                        // Around the clock, and never equal: that would be no time at all.
                        let (at, other) = match knob {
                            Knob::QuietFrom => (&mut self.cfg.quiet_from, self.cfg.quiet_to),
                            _ => (&mut self.cfg.quiet_to, self.cfg.quiet_from),
                        };
                        let turn = |v: u16| ((v as i64 / 15 + d) * 15).rem_euclid(24 * 60) as u16;
                        *at = turn(*at);
                        if *at == other {
                            *at = turn(*at);
                        }
                    }
                    Knob::LyricOffset => {
                        self.cfg.lyric_offset_ms =
                            step(self.cfg.lyric_offset_ms as i64, 100, -5000, 5000) as i32;
                        crate::modules::lyrics::set_lyric_lead_ms(self.cfg.lyric_offset_ms);
                    }
                }
                self.cfg.save();
            }
            UiAction::SetWaterGoal(g) => {
                self.water.state.goal_ml = g;
                self.water.save();
                self.cfg.daily_goal_ml = g;
                self.cfg.save();
            }
        }
        self.update_live_width();
        self.tick();
        self.paint();
        self.paint_settings();
    }
}
