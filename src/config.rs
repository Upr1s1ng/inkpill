use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use crate::json_mini::{self, JsonVal};
use crate::modules::slots::{self, Slot, Slots};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandStyle {
    TopEdge,
    FloatingPill,
    Minimal,
}

impl IslandStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TopEdge => "top_edge",
            Self::FloatingPill => "floating_pill",
            Self::Minimal => "minimal",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "floating_pill" => Self::FloatingPill,
            "minimal" => Self::Minimal,
            _ => Self::TopEdge,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub style: IslandStyle,
    /// What the resting island shows on the left, in the centre and on the right.
    pub slots: Slots,
    pub exclude_from_capture: bool,
    pub hide_in_fullscreen: bool,
    pub dual_hwnd_glass: bool,
    pub collapsed_width: f32,
    pub collapsed_height: f32,
    pub minimal_width: f32,
    pub minimal_height: f32,
    pub peek_width: f32,
    pub peek_height: f32,
    pub expanded_width: f32,
    pub expanded_height: f32,
    pub top_margin_px: f32,
    pub hover_expand_delay_ms: u64,
    pub hover_collapse_delay_ms: u64,
    pub peek_duration_ms: u64,
    pub mascot_idle_secs: u64,
    pub open_click: bool,
    pub hotkey_mods: u8,  // 0 = Ctrl+Alt, 1 = Ctrl+Shift, 2 = Win+Alt
    /// Shortcuts recorded by the user; the others use `hotkey_mods` and their own letter.
    pub hotkeys: crate::hotkeys::Custom,
    /// Quiet hours, in minutes since midnight.
    pub quiet_from: u16,
    pub quiet_to: u16,
    /// 0 = follow the album art, 1..=5 = fixed colour (see `ACCENT_THEMES`).
    pub accent_theme: u8,
    /// 0 compact (0.88x), 1 regular, 2 large (1.15x).
    pub ui_size: u8,
    /// Lyric text size: 0 small, 1 regular, 2 large.
    pub lyric_size: u8,
    /// Island corner roundness: 0 sharp, 1 default, 2 round.
    pub roundness: u8,
    /// Horizontal placement: 0 centre, 1 left, 2 right.
    pub h_position: u8,
    /// Colour theme: 0 dark, 1 light, 2 follow Windows.
    pub theme: u8,
    /// Interface language (index into `i18n::LANG_CODES`).
    pub language: u8,
    /// Show kana / Hangul lyrics in Latin letters (applies from the next song).
    pub romanize_lyrics: bool,
    pub status_ring: u8, // 0 = Water, 1 = Tasks, 2 = Off
    pub chimes_enabled: bool,
    pub daily_goal_ml: u32,
    pub bottle_size_ml: u32,
    pub pomodoro_focus_mins: u32,
    pub pomodoro_short_break_mins: u32,
    pub discord_mute_hotkey: String,
    pub discord_deafen_hotkey: String,
    /// Show the inline volume / brightness HUD when levels change.
    pub hud_enabled: bool,
    /// Peek with album art when the track changes.
    pub media_peek: bool,
    /// Lyrics panel + collapsed lyric ticker. Session-only: always starts off.
    pub show_lyrics: bool,
    /// Lyric timing shift in ms (see `lyrics::lyric_lead`).
    pub lyric_offset_ms: i32,
    /// Bit i set = the i-th tab of `ExpandedTab::ALL` is hidden from the header (Home never is).
    pub hidden_tabs: u8,
    /// Header order as indices into `ExpandedTab::ALL` (a permutation; drag tabs to change).
    pub tab_order: Vec<u8>,
    /// Bit set = that Home element is hidden (see `HOME_ITEMS`).
    pub home_hidden: u16,
    /// Peek when a download finishes and put the file on the shelf.
    pub download_alerts: bool,
    /// Peek for USB, Bluetooth and network (Wi-Fi / Ethernet / VPN) changes.
    pub device_alerts: bool,
    /// Quiet hours (22:00-07:00): only essential peeks are shown.
    pub quiet_hours: bool,
    pub power_alerts: bool,
    /// Water, task and timer reminders.
    pub reminder_alerts: bool,
    /// Caps Lock and keyboard-layout peeks.
    pub key_alerts: bool,
    /// Show the Discord mute / deafen card on the Home tab.
    pub home_discord: bool,
    /// Small mic / headset badge beside the island while muted or deafened in a call.
    pub mute_indicator: bool,
    /// Fade and let clicks through when something clickable lies under the island.
    pub step_aside: bool,
    /// Voice-call speakers beside the island: 0 off, 1 only while talking, 2 everyone (ring on speakers).
    pub speaker_mode: u8,
    /// Most avatars shown at once (1..=6); more people collapse into a "+N" chip.
    pub speaker_max: u8,
    /// Look for new releases in the background (installing is always a click).
    pub auto_update: bool,
    /// Bits of [`Flag`].
    pub flags: u32,
    /// Values of [`Pick`].
    pub picks: [u8; Pick::ALL.len()],
    /// Accent used when `accent_theme` is 6 (0xRRGGBB).
    pub accent_custom: u32,
    /// City of the Home weather card and rain alerts; empty = no weather requests.
    pub weather_city: String,
    /// Order of the cards in the right half of Home (indices into `HOME_CARDS`).
    pub home_order: Vec<u8>,
}

/// On/off options kept in one bit set (`AppConfig::flags`), so adding one needs a line here and a
/// row in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flag {
    /// Show Windows notifications as peeks.
    MirrorToasts,
    UiSounds,
    /// Drive the music bars from the real audio output.
    LiveSpectrum,
    /// The island glows gently in the cover colour while music plays.
    Glow,
    /// Show meeting apps that are using the microphone as a live call timer.
    CallTimer,
    DownloadProgress,
    RainAlerts,
    BetaUpdates,
    TranslateLyrics,
    /// Extra global shortcuts: play/pause, Discord mute, focus timer.
    MediaKeys,
    /// Auto-hide leaves a thin line on the screen edge.
    HideLine,
    /// A thin click-through line over fullscreen games.
    GameBar,
    /// The shelf offers to put files on a page for the phone. Opens a port while it is used.
    SendToPhone,
    /// A focus round holds back alerts like Do Not Disturb.
    FocusQuiet,
}

impl Flag {
    /// (flag, config key, default)
    pub const ALL: [(Flag, &'static str, bool); 14] = [
        (Flag::MirrorToasts, "mirror_toasts", false),
        (Flag::UiSounds, "ui_sounds", false),
        (Flag::LiveSpectrum, "live_spectrum", false),
        (Flag::Glow, "music_glow", true),
        (Flag::CallTimer, "call_timer", true),
        (Flag::DownloadProgress, "download_progress", true),
        (Flag::RainAlerts, "rain_alerts", true),
        (Flag::BetaUpdates, "beta_updates", false),
        (Flag::TranslateLyrics, "translate_lyrics", false),
        (Flag::MediaKeys, "media_keys", false),
        (Flag::HideLine, "hide_line", false),
        (Flag::GameBar, "game_bar", false),
        (Flag::SendToPhone, "send_to_phone", false),
        (Flag::FocusQuiet, "focus_quiet", true),
    ];
}

/// Small multiple-choice options stored by index (`AppConfig::picks`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// 0 = primary, 1-3 = the n-th display from the left, 4 = where the pointer is, 5 = all of them.
    Monitor,
    Font,
    /// Island background: 0 solid, 1 slightly see-through, 2 more.
    Opacity,
    /// Who draws: 0 = the processor (little memory), 1 = the graphics card.
    Renderer,
    /// When the resting island slides out of view: 0 never, 1 always, 2 over a maximised window,
    /// 3 over the apps listed in `autohide_apps.txt`.
    AutoHide,
    /// Springs: 0 with a little bounce, 1 quick, 2 without any overshoot.
    Motion,
    /// How long an AI agent waits for a click on its request (`agents::HOLD_SECS`).
    AgentHold,
}

impl Pick {
    /// (pick, config key, number of choices); the default is always 0.
    pub const ALL: [(Pick, &'static str, u8); 7] = [
        (Pick::Monitor, "monitor", 5),
        (Pick::Font, "font", 4),
        (Pick::Opacity, "opacity", 3),
        (Pick::Renderer, "renderer", 2),
        (Pick::AutoHide, "auto_hide", 4),
        (Pick::Motion, "motion", 3),
        (Pick::AgentHold, "agent_hold", 5),
    ];
}

/// Number of header tabs (`ExpandedTab::ALL`).
pub const TAB_COUNT: usize = 8;

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            style: IslandStyle::TopEdge,
            slots: slots::DEFAULT,
            exclude_from_capture: false,
            hide_in_fullscreen: true,
            dual_hwnd_glass: true,
            collapsed_width: 214.0,
            collapsed_height: 32.0,
            minimal_width: 148.0,
            minimal_height: 10.0,
            peek_width: 380.0,
            peek_height: 64.0,
            expanded_width: 620.0,
            expanded_height: 336.0,
            top_margin_px: 6.0,
            hover_expand_delay_ms: 130,
            hover_collapse_delay_ms: 260,
            peek_duration_ms: 2500,
            mascot_idle_secs: 40,
            open_click: false,
            hotkey_mods: 0,
            hotkeys: Default::default(),
            quiet_from: 22 * 60,
            quiet_to: 7 * 60,
            accent_theme: 0,
            ui_size: 1,
            lyric_size: 1,
            roundness: 1,
            h_position: 0,
            theme: 0,
            language: 0,
            romanize_lyrics: false,
            status_ring: 0,
            chimes_enabled: true,
            daily_goal_ml: 2000,
            bottle_size_ml: 500,
            pomodoro_focus_mins: 25,
            pomodoro_short_break_mins: 5,
            discord_mute_hotkey: "F13".into(),
            discord_deafen_hotkey: "F14".into(),
            hud_enabled: true,
            media_peek: true,
            show_lyrics: false,
            lyric_offset_ms: 900,
            hidden_tabs: 0,
            tab_order: (0..TAB_COUNT as u8).collect(),
            // The system and calendar cards are opt-in; weather only shows once a city is set.
            home_hidden: 1 << 8 | HOME_CALENDAR,
            download_alerts: true,
            device_alerts: true,
            quiet_hours: false,
            power_alerts: true,
            reminder_alerts: true,
            key_alerts: true,
            home_discord: false,
            mute_indicator: true,
            step_aside: true,
            speaker_mode: 1,
            speaker_max: 3,
            auto_update: true,
            flags: Flag::ALL.iter().filter(|f| f.2).fold(0, |a, f| a | 1 << f.0 as u32),
            picks: [0; Pick::ALL.len()],
            accent_custom: 0x84_76_FF,
            weather_city: String::new(),
            home_order: vec![0, 5, 1, 2, 3, 4],
        }
    }
}

/// Parses "2,0,1" as a permutation of `0..n`; anything else is rejected.
fn parse_order(s: &str, n: usize) -> Option<Vec<u8>> {
    let v: Vec<u8> = s.split(',').filter_map(|p| p.trim().parse().ok()).collect();
    let mut sorted = v.clone();
    sorted.sort_unstable();
    (sorted == (0..n as u8).collect::<Vec<_>>()).then_some(v)
}

fn order_text(v: &[u8]) -> JsonVal {
    JsonVal::Str(v.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","))
}

pub fn app_data_dir() -> PathBuf {
    // Portable mode: a `portable.txt` next to the exe keeps all data in `data\` beside it.
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
    {
        if exe_dir.join("portable.txt").exists() {
            let dir = exe_dir.join("data");
            let _ = fs::create_dir_all(&dir);
            return dir;
        }
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = crate::legacy::data_dir(&base);
    let _ = fs::create_dir_all(&dir);
    dir
}

impl AppConfig {
    pub fn on(&self, f: Flag) -> bool {
        self.flags & (1 << f as u32) != 0
    }

    pub fn set_flag(&mut self, f: Flag, on: bool) {
        self.flags = self.flags & !(1 << f as u32) | (on as u32) << f as u32;
    }

    pub fn pick(&self, p: Pick) -> u8 {
        self.picks[p as usize]
    }

    fn set_picks(&mut self, from: &Self, which: &[Pick]) {
        for p in which {
            self.picks[*p as usize] = from.pick(*p);
        }
    }

    pub fn shows(&self, s: Slot) -> bool {
        self.slots.contains(&s)
    }

    /// Pushes settings that the renderer reads from globals.
    pub fn apply_globals(&self) {
        use std::sync::atomic::Ordering::Relaxed;
        crate::state::LYRIC_SIZE.store(self.lyric_size, Relaxed);
        crate::i18n::set_lang(self.language);
        crate::state::FONT.store(self.pick(Pick::Font), Relaxed);
        crate::state::OPACITY.store(self.pick(Pick::Opacity), Relaxed);
        crate::os::d2d::USE_GPU.store(self.pick(Pick::Renderer) == 1, Relaxed);
        crate::modules::spectrum::ENABLED.store(self.on(Flag::LiveSpectrum), Relaxed);
        crate::modules::translate::set_lyrics(self.on(Flag::TranslateLyrics), self.language);
        crate::modules::romanize::ROMANIZE.store(self.romanize_lyrics, Relaxed);
        crate::state::ROUNDNESS.store(self.roundness, Relaxed);
        crate::state::LIGHT_THEME.store(
            self.theme == 1 || (self.theme == 2 && crate::state::windows_uses_light()),
            Relaxed,
        );
    }

    /// Puts the settings shown on one Settings page (see `SETTINGS_PAGES`) back to their defaults.
    pub fn reset_page(&mut self, page: u8) {
        let d = Self::default();
        let flags: &[Flag] = match page {
            0 => {
                self.hide_in_fullscreen = d.hide_in_fullscreen;
                self.exclude_from_capture = d.exclude_from_capture;
                self.hotkey_mods = d.hotkey_mods;
                self.hotkeys = d.hotkeys;
                &[Flag::MediaKeys, Flag::SendToPhone]
            }
            1 => {
                self.slots = d.slots;
                self.status_ring = d.status_ring;
                self.mascot_idle_secs = d.mascot_idle_secs;
                self.set_picks(&d, &[Pick::AutoHide]);
                &[Flag::HideLine, Flag::GameBar]
            }
            2 => {
                self.open_click = d.open_click;
                self.step_aside = d.step_aside;
                self.hover_expand_delay_ms = d.hover_expand_delay_ms;
                self.hover_collapse_delay_ms = d.hover_collapse_delay_ms;
                self.top_margin_px = d.top_margin_px;
                self.set_picks(&d, &[Pick::Motion]);
                &[]
            }
            3 => {
                self.peek_duration_ms = d.peek_duration_ms;
                self.hud_enabled = d.hud_enabled;
                self.download_alerts = d.download_alerts;
                self.device_alerts = d.device_alerts;
                self.power_alerts = d.power_alerts;
                self.reminder_alerts = d.reminder_alerts;
                self.key_alerts = d.key_alerts;
                self.quiet_hours = d.quiet_hours;
                (self.quiet_from, self.quiet_to) = (d.quiet_from, d.quiet_to);
                self.chimes_enabled = d.chimes_enabled;
                self.mute_indicator = d.mute_indicator;
                self.speaker_mode = d.speaker_mode;
                self.speaker_max = d.speaker_max;
                &[Flag::MirrorToasts, Flag::RainAlerts, Flag::UiSounds, Flag::CallTimer, Flag::DownloadProgress, Flag::FocusQuiet]
            }
            4 => {
                self.style = d.style;
                self.theme = d.theme;
                self.accent_theme = d.accent_theme;
                self.ui_size = d.ui_size;
                self.roundness = d.roundness;
                self.h_position = d.h_position;
                self.lyric_size = d.lyric_size;
                self.romanize_lyrics = d.romanize_lyrics;
                self.language = d.language;
                self.home_discord = d.home_discord;
                self.hidden_tabs = d.hidden_tabs;
                self.tab_order = d.tab_order.clone();
                self.home_hidden = d.home_hidden;
                self.home_order = d.home_order.clone();
                self.set_picks(&d, &[Pick::Monitor, Pick::Font, Pick::Opacity, Pick::Renderer]);
                &[Flag::Glow]
            }
            5 => {
                self.lyric_offset_ms = d.lyric_offset_ms;
                self.daily_goal_ml = d.daily_goal_ml;
                self.bottle_size_ml = d.bottle_size_ml;
                self.pomodoro_focus_mins = d.pomodoro_focus_mins;
                self.pomodoro_short_break_mins = d.pomodoro_short_break_mins;
                &[Flag::LiveSpectrum, Flag::TranslateLyrics]
            }
            _ => &[],
        };
        for f in flags {
            self.set_flag(*f, d.on(*f));
        }
    }

    /// One-line, secret-free summary of the settings for bug reports.
    pub fn summary(&self) -> String {
        format!(
            "style={:?} hud={} downloads={} devices={} quiet_hours={} lyrics={} hidden_tabs={:#04x} auto_update={} peek_ms={}",
            self.style, self.hud_enabled, self.download_alerts, self.device_alerts, self.quiet_hours, self.show_lyrics, self.hidden_tabs, self.auto_update, self.peek_duration_ms
        )
    }

    pub fn load() -> Self {
        Self::load_from(&app_data_dir().join("config.json"))
    }

    /// Loads settings from any config file (used by Import settings).
    pub fn load_from(path: &std::path::Path) -> Self {
        let path = path.to_path_buf();
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let Ok(JsonVal::Obj(map)) = json_mini::parse(&raw) else {
            // Keep the unreadable file for the user instead of silently overwriting it on the next save.
            let _ = fs::copy(&path, path.with_file_name("config.bad.json"));
            return Self::default();
        };
        let mut cfg = Self::default();
        if let Some(s) = map.get("style").and_then(JsonVal::as_str) {
            cfg.style = IslandStyle::from_str(s);
        }
        if let Some(v) = map.get("slots").and_then(JsonVal::as_str).and_then(slots::from_text) {
            cfg.slots = v;
        } else if map.get("mascot_enabled").and_then(JsonVal::as_bool) == Some(false) {
            // Until v0.1.83 the eyes were an option of their own.
            cfg.slots[1] = Slot::Nothing;
        }
        if let Some(b) = map.get("exclude_from_capture").and_then(JsonVal::as_bool) {
            cfg.exclude_from_capture = b;
        }
        if let Some(b) = map.get("hide_in_games").and_then(JsonVal::as_bool) {
            cfg.hide_in_fullscreen = b;
        }
        if let Some(b) = map.get("dual_hwnd_glass").and_then(JsonVal::as_bool) {
            cfg.dual_hwnd_glass = b;
        }
        if let Some(n) = map.get("peek_duration_ms").and_then(JsonVal::as_f64) {
            cfg.peek_duration_ms = n.clamp(800.0, 10000.0) as u64;
        }
        if let Some(s) = map.get("discord_mute_hotkey").and_then(JsonVal::as_str) {
            // The old default (Ctrl+Shift+M) also hit the focused app; F13 is invisible to everything.
            cfg.discord_mute_hotkey = if s == "Ctrl+Shift+M" {
                "F13".to_string()
            } else {
                s.to_string()
            };
        }
        if let Some(s) = map.get("discord_deafen_hotkey").and_then(JsonVal::as_str) {
            cfg.discord_deafen_hotkey = if s == "Ctrl+Shift+D" {
                "F14".to_string()
            } else {
                s.to_string()
            };
        }
        if let Some(b) = map.get("hud_enabled").and_then(JsonVal::as_bool) {
            cfg.hud_enabled = b;
        }
        if let Some(b) = map.get("media_peek").and_then(JsonVal::as_bool) {
            cfg.media_peek = b;
        }
        if let Some(n) = map.get("top_margin_px").and_then(JsonVal::as_f64) {
            cfg.top_margin_px = (n as f32).clamp(0.0, 40.0);
        }
        if let Some(n) = map.get("hover_expand_delay_ms").and_then(JsonVal::as_f64) {
            cfg.hover_expand_delay_ms = n.clamp(0.0, 1500.0) as u64;
        }
        if let Some(n) = map.get("hover_collapse_delay_ms").and_then(JsonVal::as_f64) {
            cfg.hover_collapse_delay_ms = n.clamp(0.0, 3000.0) as u64;
        }
        if let Some(n) = map.get("mascot_idle_secs").and_then(JsonVal::as_f64) {
            cfg.mascot_idle_secs = n.clamp(5.0, 600.0) as u64;
        }
        if let Some(n) = map.get("lyric_offset_ms").and_then(JsonVal::as_f64) {
            cfg.lyric_offset_ms = n as i32;
        }
        crate::modules::lyrics::set_lyric_lead_ms(cfg.lyric_offset_ms);
        if let Some(b) = map.get("show_lyrics").and_then(JsonVal::as_bool) {
            cfg.show_lyrics = b;
        }
        if let Some(n) = map.get("home_hidden").and_then(JsonVal::as_f64) {
            cfg.home_hidden = n as u16;
        }
        if let Some(s) = map.get("tab_order").and_then(JsonVal::as_str) {
            if let Some(v) = parse_order(s, TAB_COUNT) {
                cfg.tab_order = v;
            }
        }
        if let Some(n) = map.get("hidden_tabs").and_then(JsonVal::as_f64) {
            cfg.hidden_tabs = (n as u8) & !1;
        }
        for (f, key, _) in Flag::ALL {
            if let Some(b) = map.get(key).and_then(JsonVal::as_bool) {
                cfg.set_flag(f, b);
            }
        }
        for (p, key, n) in Pick::ALL {
            if let Some(v) = map.get(key).and_then(JsonVal::as_f64) {
                cfg.picks[p as usize] = (v as u8).min(n - 1);
            }
        }
        if !map.contains_key("motion") && map.get("fast_animation").and_then(JsonVal::as_bool) == Some(true) {
            cfg.picks[Pick::Motion as usize] = 1;
        }
        if let Some(n) = map.get("accent_custom").and_then(JsonVal::as_f64) {
            cfg.accent_custom = n as u32 & 0xFF_FF_FF;
        }
        if let Some(s) = map.get("weather_city").and_then(JsonVal::as_str) {
            cfg.weather_city = s.chars().filter(|c| !c.is_control()).take(60).collect();
        }
        if let Some(v) = map
            .get("home_order")
            .and_then(JsonVal::as_str)
            .and_then(|s| parse_order(s, HOME_CARDS.len()))
        {
            cfg.home_order = v;
        } else if map.contains_key("home_hidden") {
            // Saved before v0.1.87, which added the calendar card.
            cfg.home_hidden |= HOME_CALENDAR;
            if let Some(mut v) = map.get("home_order").and_then(JsonVal::as_str).and_then(|s| parse_order(s, 5)) {
                v.insert(1, 5);
                cfg.home_order = v;
            }
        }
        if let Some(b) = map.get("download_alerts").and_then(JsonVal::as_bool) {
            cfg.download_alerts = b;
        }
        if let Some(b) = map.get("reminder_alerts").and_then(JsonVal::as_bool) {
            cfg.reminder_alerts = b;
        }
        if let Some(b) = map.get("key_alerts").and_then(JsonVal::as_bool) {
            cfg.key_alerts = b;
        }
        if let Some(b) = map.get("power_alerts").and_then(JsonVal::as_bool) {
            cfg.power_alerts = b;
        }
        if let Some(b) = map.get("quiet_hours").and_then(JsonVal::as_bool) {
            cfg.quiet_hours = b;
        }
        if let Some(b) = map.get("device_alerts").and_then(JsonVal::as_bool) {
            cfg.device_alerts = b;
        }
        if let Some(n) = map.get("speaker_mode").and_then(JsonVal::as_f64) {
            cfg.speaker_mode = (n as u8).min(2);
        }
        if let Some(n) = map.get("speaker_max").and_then(JsonVal::as_f64) {
            cfg.speaker_max = (n as u8).clamp(1, 6);
        }
        if let Some(b) = map.get("mute_indicator").and_then(JsonVal::as_bool) {
            cfg.mute_indicator = b;
        }
        if let Some(b) = map.get("step_aside").and_then(JsonVal::as_bool) {
            cfg.step_aside = b;
        }
        if let Some(b) = map.get("home_discord").and_then(JsonVal::as_bool) {
            cfg.home_discord = b;
        }
        if let Some(b) = map.get("auto_update").and_then(JsonVal::as_bool) {
            cfg.auto_update = b;
        }
        if let Some(b) = map.get("open_click").and_then(JsonVal::as_bool) {
            cfg.open_click = b;
        }
        if let Some(n) = map.get("hotkey_mods").and_then(JsonVal::as_f64) {
            cfg.hotkey_mods = (n as u8).min(2);
        }
        if let Some(s) = map.get("hotkeys").and_then(JsonVal::as_str) {
            cfg.hotkeys = crate::hotkeys::load(s);
        }
        // Up to 0.1.87 there were three fixed windows.
        match map.get("quiet_window").and_then(JsonVal::as_f64) {
            Some(1.0) => (cfg.quiet_from, cfg.quiet_to) = (23 * 60, 8 * 60),
            Some(2.0) => (cfg.quiet_from, cfg.quiet_to) = (0, 6 * 60),
            _ => {}
        }
        if let Some(n) = map.get("quiet_from").and_then(JsonVal::as_f64) {
            cfg.quiet_from = n.clamp(0.0, 1439.0) as u16;
        }
        if let Some(n) = map.get("quiet_to").and_then(JsonVal::as_f64) {
            cfg.quiet_to = n.clamp(0.0, 1439.0) as u16;
        }
        if let Some(n) = map.get("lyric_size").and_then(JsonVal::as_f64) {
            cfg.lyric_size = (n as u8).min(2);
        }
        if let Some(b) = map.get("romanize_lyrics").and_then(JsonVal::as_bool) {
            cfg.romanize_lyrics = b;
        }
        if let Some(n) = map.get("language").and_then(JsonVal::as_f64) {
            cfg.language = (n as u8).min(7);
        }
        if let Some(n) = map.get("theme").and_then(JsonVal::as_f64) {
            cfg.theme = (n as u8).min(2);
        }
        if let Some(n) = map.get("h_position").and_then(JsonVal::as_f64) {
            cfg.h_position = (n as u8).min(2);
        }
        if let Some(n) = map.get("roundness").and_then(JsonVal::as_f64) {
            cfg.roundness = (n as u8).min(2);
        }
        if let Some(n) = map.get("ui_size").and_then(JsonVal::as_f64) {
            cfg.ui_size = (n as u8).min(2);
        }
        if let Some(n) = map.get("accent_theme").and_then(JsonVal::as_f64) {
            cfg.accent_theme = (n as u8).min(6);
        }
        if let Some(n) = map.get("status_ring").and_then(JsonVal::as_f64) {
            cfg.status_ring = (n as u8).min(2);
        }
        if let Some(b) = map.get("chimes_enabled").and_then(JsonVal::as_bool) {
            cfg.chimes_enabled = b;
        }
        if let Some(n) = map.get("daily_goal_ml").and_then(JsonVal::as_f64) {
            cfg.daily_goal_ml = (n as u32).clamp(500, 6000);
        }
        if let Some(n) = map.get("bottle_size_ml").and_then(JsonVal::as_f64) {
            cfg.bottle_size_ml = (n as u32).clamp(100, 2000);
        }
        if let Some(n) = map.get("pomodoro_focus_mins").and_then(JsonVal::as_f64) {
            cfg.pomodoro_focus_mins = (n as u32).clamp(1, 180);
        }
        if let Some(n) = map
            .get("pomodoro_short_break_mins")
            .and_then(JsonVal::as_f64)
        {
            cfg.pomodoro_short_break_mins = (n as u32).clamp(1, 60);
        }
        cfg
    }

    pub fn save(&self) {
        let mut map = BTreeMap::new();
        map.insert("style".into(), JsonVal::Str(self.style.as_str().into()));
        map.insert("slots".into(), JsonVal::Str(slots::to_text(&self.slots)));
        map.insert(
            "exclude_from_capture".into(),
            JsonVal::Bool(self.exclude_from_capture),
        );
        map.insert(
            "hide_in_games".into(),
            JsonVal::Bool(self.hide_in_fullscreen),
        );
        map.insert(
            "dual_hwnd_glass".into(),
            JsonVal::Bool(self.dual_hwnd_glass),
        );
        map.insert(
            "peek_duration_ms".into(),
            JsonVal::Num(self.peek_duration_ms as f64),
        );
        map.insert("hud_enabled".into(), JsonVal::Bool(self.hud_enabled));
        map.insert("media_peek".into(), JsonVal::Bool(self.media_peek));
        map.insert("top_margin_px".into(), JsonVal::Num(self.top_margin_px as f64));
        map.insert(
            "hover_expand_delay_ms".into(),
            JsonVal::Num(self.hover_expand_delay_ms as f64),
        );
        map.insert(
            "hover_collapse_delay_ms".into(),
            JsonVal::Num(self.hover_collapse_delay_ms as f64),
        );
        map.insert(
            "mascot_idle_secs".into(),
            JsonVal::Num(self.mascot_idle_secs as f64),
        );
        map.insert(
            "download_alerts".into(),
            JsonVal::Bool(self.download_alerts),
        );
        map.insert("show_lyrics".into(), JsonVal::Bool(self.show_lyrics));
        map.insert(
            "lyric_offset_ms".into(),
            JsonVal::Num(self.lyric_offset_ms as f64),
        );
        map.insert("home_hidden".into(), JsonVal::Num(self.home_hidden as f64));
        map.insert("hidden_tabs".into(), JsonVal::Num(self.hidden_tabs as f64));
        map.insert(
            "tab_order".into(),
            order_text(&self.tab_order),
        );
        map.insert("home_order".into(), order_text(&self.home_order));
        for (f, key, _) in Flag::ALL {
            map.insert(key.into(), JsonVal::Bool(self.on(f)));
        }
        for (p, key, _) in Pick::ALL {
            map.insert(key.into(), JsonVal::Num(self.pick(p) as f64));
        }
        map.insert("accent_custom".into(), JsonVal::Num(self.accent_custom as f64));
        map.insert("weather_city".into(), JsonVal::Str(self.weather_city.clone()));
        map.insert("quiet_hours".into(), JsonVal::Bool(self.quiet_hours));
        map.insert("power_alerts".into(), JsonVal::Bool(self.power_alerts));
        map.insert(
            "reminder_alerts".into(),
            JsonVal::Bool(self.reminder_alerts),
        );
        map.insert("key_alerts".into(), JsonVal::Bool(self.key_alerts));
        map.insert("device_alerts".into(), JsonVal::Bool(self.device_alerts));
        map.insert("home_discord".into(), JsonVal::Bool(self.home_discord));
        map.insert("mute_indicator".into(), JsonVal::Bool(self.mute_indicator));
        map.insert("step_aside".into(), JsonVal::Bool(self.step_aside));
        map.insert("speaker_mode".into(), JsonVal::Num(self.speaker_mode as f64));
        map.insert("speaker_max".into(), JsonVal::Num(self.speaker_max as f64));
        map.insert("auto_update".into(), JsonVal::Bool(self.auto_update));
        map.insert("open_click".into(), JsonVal::Bool(self.open_click));
        map.insert("hotkey_mods".into(), JsonVal::Num(self.hotkey_mods as f64));
        map.insert("hotkeys".into(), JsonVal::Str(crate::hotkeys::save(&self.hotkeys)));
        map.insert(
            "quiet_from".into(),
            JsonVal::Num(self.quiet_from as f64),
        );
        map.insert(
            "quiet_to".into(),
            JsonVal::Num(self.quiet_to as f64),
        );
        map.insert("ui_size".into(), JsonVal::Num(self.ui_size as f64));
        map.insert("lyric_size".into(), JsonVal::Num(self.lyric_size as f64));
        map.insert("roundness".into(), JsonVal::Num(self.roundness as f64));
        map.insert("h_position".into(), JsonVal::Num(self.h_position as f64));
        map.insert("theme".into(), JsonVal::Num(self.theme as f64));
        map.insert("language".into(), JsonVal::Num(self.language as f64));
        map.insert("romanize_lyrics".into(), JsonVal::Bool(self.romanize_lyrics));
        map.insert(
            "accent_theme".into(),
            JsonVal::Num(self.accent_theme as f64),
        );
        map.insert("status_ring".into(), JsonVal::Num(self.status_ring as f64));
        map.insert("chimes_enabled".into(), JsonVal::Bool(self.chimes_enabled));
        map.insert(
            "daily_goal_ml".into(),
            JsonVal::Num(self.daily_goal_ml as f64),
        );
        map.insert(
            "bottle_size_ml".into(),
            JsonVal::Num(self.bottle_size_ml as f64),
        );
        map.insert(
            "pomodoro_focus_mins".into(),
            JsonVal::Num(self.pomodoro_focus_mins as f64),
        );
        map.insert(
            "pomodoro_short_break_mins".into(),
            JsonVal::Num(self.pomodoro_short_break_mins as f64),
        );
        map.insert(
            "discord_mute_hotkey".into(),
            JsonVal::Str(self.discord_mute_hotkey.clone()),
        );
        map.insert(
            "discord_deafen_hotkey".into(),
            JsonVal::Str(self.discord_deafen_hotkey.clone()),
        );
        let path = app_data_dir().join("config.json");
        let _ = crate::util::write_atomic(path, json_mini::to_string_pretty(&JsonVal::Obj(map)));
    }
}

/// Elements of the Home tab that can be switched off (bit = index into `AppConfig::home_hidden`).
pub const HOME_ITEMS: [&str; 10] = [
    "Clock", "Week", "Tasks", "Water", "Focus", "Launch", "Player", "Weather", "System", "Calendar",
];
/// Bit of the calendar card; it appears once a calendar is connected.
pub const HOME_CALENDAR: u16 = 1 << 9;

/// Cards in the right half of Home, in their default order (see `AppConfig::home_order`).
pub const HOME_CARDS: [&str; 6] = ["Week", "Rings", "Weather", "System", "Launch", "Calendar"];

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str, body: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("inkpill-cfg-test-{}-{name}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let p = dir.join("config.json");
        fs::write(&p, body).unwrap();
        p
    }

    #[test]
    fn missing_file_gives_defaults() {
        let p = std::env::temp_dir()
            .join("inkpill-cfg-does-not-exist")
            .join("config.json");
        assert_eq!(
            AppConfig::load_from(&p).ui_size,
            AppConfig::default().ui_size
        );
    }

    #[test]
    fn corrupt_file_gives_defaults_and_is_kept() {
        let p = tmp("corrupt", "{ not json ]]");
        let c = AppConfig::load_from(&p);
        assert_eq!(c.peek_duration_ms, AppConfig::default().peek_duration_ms);
        assert!(p.with_file_name("config.bad.json").exists());
    }

    #[test]
    fn wrong_types_and_unknown_keys_are_ignored() {
        let p = tmp(
            "types",
            r#"{"hud_enabled":"yes","ui_size":"big","future_key":[1,2],"theme":99,"peek_duration_ms":1}"#,
        );
        let c = AppConfig::load_from(&p);
        assert!(c.hud_enabled);
        assert_eq!(c.ui_size, 1);
        assert_eq!(c.theme, 2); // clamped
        assert_eq!(c.peek_duration_ms, 800); // clamped
    }

    #[test]
    fn old_quiet_windows_become_times() {
        let times = |body: &str| {
            let c = AppConfig::load_from(&tmp("quiet", body));
            (c.quiet_from, c.quiet_to)
        };
        assert_eq!(times("{}"), (1320, 420));
        assert_eq!(times(r#"{"quiet_window":0}"#), (1320, 420));
        assert_eq!(times(r#"{"quiet_window":1}"#), (1380, 480));
        assert_eq!(times(r#"{"quiet_window":2}"#), (0, 360));
        assert_eq!(times(r#"{"quiet_from":1275,"quiet_to":390}"#), (1275, 390));
        assert_eq!(times(r#"{"quiet_from":-5,"quiet_to":9999}"#), (0, 1439));
    }

    #[test]
    fn bad_tab_order_is_rejected() {
        for body in [
            r#"{"tab_order":"0,0,1,2,3,4,5,6"}"#,
            r#"{"tab_order":"0,1,2"}"#,
            r#"{"tab_order":"9,1,2,3,4,5,6,7"}"#,
        ] {
            let c = AppConfig::load_from(&tmp("order", body));
            assert_eq!(c.tab_order, (0..TAB_COUNT as u8).collect::<Vec<_>>());
        }
        let c = AppConfig::load_from(&tmp("order-ok", r#"{"tab_order":"7,6,5,4,3,2,1,0"}"#));
        assert_eq!(c.tab_order[0], 7);
    }

    #[test]
    fn flags_and_picks_load_and_clamp() {
        let c = AppConfig::load_from(&tmp(
            "flags",
            r#"{"mirror_toasts":true,"music_glow":false,"font":99,"home_order":"4,3,2,1,0","home_hidden":0,"accent_custom":16711680}"#,
        ));
        assert!(c.on(Flag::MirrorToasts) && !c.on(Flag::Glow) && c.on(Flag::CallTimer));
        assert_eq!(c.pick(Pick::Font), 3);
        // The calendar card joins an older order, switched off.
        assert_eq!((c.home_order.as_slice(), c.home_hidden), (&[4u8, 5, 3, 2, 1, 0][..], HOME_CALENDAR));
        assert_eq!(c.accent_custom, 0xFF0000);
        let d = AppConfig::load_from(&tmp("flags2", r#"{"home_order":"0,0,1,2,3"}"#));
        assert_eq!(d.home_order, AppConfig::default().home_order);
        let e = AppConfig::load_from(&tmp("flags3", r#"{"home_order":"5,4,3,2,1,0","home_hidden":0}"#));
        assert_eq!((e.home_order[0], e.home_hidden), (5, 0));
    }

    #[test]
    fn slots_load_and_old_options_carry_over() {
        let c = AppConfig::load_from(&tmp("slots", r#"{"slots":"date,clock,devices","mascot_enabled":false,"motion":2,"fast_animation":true}"#));
        assert_eq!(c.slots, [Slot::Date, Slot::Clock, Slot::Devices]);
        assert_eq!(c.pick(Pick::Motion), 2);
        let c = AppConfig::load_from(&tmp("slots-bad", r#"{"slots":"date,clock"}"#));
        assert_eq!(c.slots, slots::DEFAULT);
        let c = AppConfig::load_from(&tmp("slots-old", r#"{"mascot_enabled":false,"fast_animation":true}"#));
        assert_eq!(c.slots, [Slot::Clock, Slot::Nothing, Slot::Battery]);
        assert_eq!(c.pick(Pick::Motion), 1);
    }

    #[test]
    fn each_page_restores_only_its_own_settings() {
        let mut c = AppConfig { picks: [1; Pick::ALL.len()], slots: [Slot::Net; 3], ..Default::default() };
        c.reset_page(4);
        assert_eq!((c.pick(Pick::Font), c.pick(Pick::Motion), c.pick(Pick::AutoHide)), (0, 1, 1));
        c.reset_page(2);
        assert_eq!((c.pick(Pick::Motion), c.pick(Pick::AutoHide)), (0, 1));
        assert_eq!(c.slots, [Slot::Net; 3]);
        c.reset_page(1);
        assert_eq!((c.pick(Pick::AutoHide), c.slots), (0, slots::DEFAULT));
    }

    #[test]
    fn home_tab_can_never_be_hidden() {
        let c = AppConfig::load_from(&tmp("hidden", r#"{"hidden_tabs":255}"#));
        assert_eq!(c.hidden_tabs & 1, 0);
    }

    #[test]
    fn legacy_discord_hotkeys_migrate() {
        let c = AppConfig::load_from(&tmp(
            "hk",
            r#"{"discord_mute_hotkey":"Ctrl+Shift+M","discord_deafen_hotkey":"Ctrl+Shift+D"}"#,
        ));
        assert_eq!(
            (
                c.discord_mute_hotkey.as_str(),
                c.discord_deafen_hotkey.as_str()
            ),
            ("F13", "F14")
        );
    }

    #[test]
    fn truncated_json_never_panics() {
        let full = r#"{"style":"minimal","hud_enabled":false,"tab_order":"0,1,2,3,4,5,6,7","lyric_offset_ms":-300}"#;
        for i in 0..full.len() {
            if full.is_char_boundary(i) {
                let _ = AppConfig::load_from(&tmp("trunc", &full[..i]));
            }
        }
    }
}
