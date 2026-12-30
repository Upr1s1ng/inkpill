
use std::collections::VecDeque;
use std::time::Instant;

use crate::config::{AppConfig, Flag, IslandStyle, Pick};
use crate::modules::devices::NetKind;

/// Which tool the Focus tab is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusMode {
    Pomodoro,
    Timer,
    Stopwatch,
}

impl FocusMode {
    pub const ALL: [Self; 3] = [Self::Pomodoro, Self::Timer, Self::Stopwatch];

    pub fn label(self) -> &'static str {
        match self {
            Self::Pomodoro => "Focus",
            Self::Timer => "Timer",
            Self::Stopwatch => "Stopwatch",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandState {
    Hidden,
    Collapsed,
    Peek,
    Expanded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpandedTab {
    Today,
    Media,
    Tasks,
    Timer,
    Water,
    Shelf,
    HUD,
    Discord,
    Settings,
    /// The list of mirrored notifications.
    Alerts,
}

impl ExpandedTab {
    /// Tabs shown in the header, in order (Settings lives behind the gear, Alerts behind the bell).
    pub const ALL: [Self; 8] = [
        Self::Today,
        Self::Media,
        Self::Tasks,
        Self::Timer,
        Self::Water,
        Self::Shelf,
        Self::HUD,
        Self::Discord,
    ];

    /// All header tabs in the user's order.
    pub fn ordered(order: &[u8]) -> Vec<Self> {
        order.iter().filter_map(|&i| Self::ALL.get(i as usize).copied()).collect()
    }

    /// Visible header tabs in the user's order.
    pub fn visible_ordered(hidden: u8, order: &[u8]) -> Vec<Self> {
        Self::ordered(order)
            .into_iter()
            .filter(|t| {
                let i = Self::ALL.iter().position(|a| a == t).unwrap_or(0);
                i == 0 || hidden & (1 << i) == 0
            })
            .collect()
    }

    /// Tabs currently shown in the header (hidden ones come from `hidden_tabs`).
    pub fn visible(hidden: u8) -> Vec<Self> {
        Self::ALL
            .iter()
            .enumerate()
            .filter(|(i, _)| *i == 0 || hidden & (1 << i) == 0)
            .map(|(_, t)| *t)
            .collect()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Today => "Home",
            Self::Media => "Music",
            Self::Tasks => "Tasks",
            Self::Timer => "Focus",
            Self::Water => "Water",
            Self::Shelf => "Shelf",
            Self::HUD => "Controls",
            Self::Discord => "Discord",
            Self::Settings => "Settings",
            Self::Alerts => "Notifications",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MascotMood {
    Awake,
    Blink,
    Doze,
    Wave,
}

/// Critically damped spring for snappy transitions that settle cleanly to 0 velocity.
/// Set from the Windows "Show animations" setting; springs snap while true.
/// Whether Windows apps are set to the light theme (registry AppsUseLightTheme).
pub fn windows_uses_light() -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ};
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), Some(0), KEY_READ, &mut k).is_err() {
            return false;
        }
        let mut v = 0u32;
        let mut n = 4u32;
        let ok = RegQueryValueExW(k, w!("AppsUseLightTheme"), None, None, Some(&mut v as *mut u32 as *mut u8), Some(&mut n)).is_ok();
        let _ = RegCloseKey(k);
        ok && v == 1
    }
}

/// Font family and background opacity choices (`config::Pick`), and Windows high contrast.
pub static FONT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub static OPACITY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub static HIGH_CONTRAST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// True while the light theme is active (resolved from `cfg.theme`, 2 = follow Windows).
pub static LIGHT_THEME: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Lyric text size (0 small, 1 regular, 2 large) and island corner roundness (0 sharp, 1 default, 2 round).
pub static LYRIC_SIZE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);
pub static ROUNDNESS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);

pub fn radius_scale() -> f32 {
    [0.55, 1.0, 1.35][ROUNDNESS.load(std::sync::atomic::Ordering::Relaxed).min(2) as usize]
}

pub static REDUCED_MOTION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Widest the collapsed island may grow (DIP, f32 bits; 0 = unset), leaving room for the
/// mute badge / speaker avatars. Shared by the width calculation and the ticker wrap.
pub static MAX_ISLAND_W: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[derive(Debug, Clone)]
pub struct SpringValue {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
}

impl SpringValue {
    pub fn new(initial: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
        }
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    pub fn is_moving(&self) -> bool {
        (self.value - self.target).abs() > 0.08 || self.velocity.abs() > 0.15
    }

    /// `motion` is `Pick::Motion`.
    pub fn step(&mut self, dt: f32, motion: u8) -> bool {
        self.step_motion(dt, motion, REDUCED_MOTION.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// `reduced` (Windows "animation effects" off) jumps straight to the target.
    pub fn step_motion(&mut self, dt: f32, motion: u8, reduced: bool) -> bool {
        if reduced {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        let dt = dt.clamp(0.001, 0.05);
        let (stiffness, damping) = match motion {
            1 => (540.0_f32, 40.0_f32),
            // Critically damped: it never goes past where it is heading.
            2 => (300.0, 35.0),
            // Slightly under-damped (zeta ~0.78): a subtle settle-bounce like iOS.
            _ => (380.0, 30.0),
        };
        let sub_dt = 0.004166_f32;
        let mut remaining = dt;
        while remaining > 0.0 {
            let step_dt = remaining.min(sub_dt);
            let accel = stiffness * (self.target - self.value) - damping * self.velocity;
            self.velocity += accel * step_dt;
            self.value += self.velocity * step_dt;
            remaining -= step_dt;
        }

        if !self.is_moving() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        true
    }
}

/// Height of the line auto-hide may leave.
const LINE_H: f32 = 3.0;
/// Most peeks kept waiting at once.
const PEEK_QUEUE: usize = 4;
/// Most alerts remembered while the island could not show them.
const AWAY_MAX: usize = 50;

/// What a transient peek is about; drives its icon, size and layout.
#[derive(Debug, Clone, PartialEq)]
pub enum PeekKind {
    Media,
    Volume { level: f32, muted: bool },
    Brightness(f32),
    Charging { pct: u8, plugged: bool },
    LowBattery(u8),
    CapsLock(bool),
    /// The microphone was muted (true) or switched back on.
    Mic(bool),
    Layout,
    Water,
    Task,
    /// A timer ran out.
    Timer,
    /// A timer or the stopwatch was started from the command bar.
    TimerStarted,
    /// Default audio output changed; true when it looks like headphones.
    AudioDevice(bool),
    /// A download finished (the file was added to the shelf).
    Download,
    /// An image landed on the clipboard (e.g. a Win+Shift+S snip).
    Image,
    /// A USB device was plugged in (true) or removed (false).
    Usb(bool),
    /// A Bluetooth device connected or disconnected, with its battery level if it says.
    Bluetooth { connected: bool, level: Option<u8> },
    /// A connected Bluetooth device is running out.
    DeviceLow(u8),
    /// Wi-Fi / Ethernet / VPN came up or went down.
    Network { kind: NetKind, up: bool },
    /// Something was copied to the clipboard (command bar results).
    Copied,
    /// A command could not be carried out.
    Notice,
    /// Something worth knowing (settings saved, a new version).
    Info,
    /// A calendar event is about to start (local-epoch seconds; `Event::join`).
    Meeting { start: i64, join: u64 },
    /// Sent by a script or another program through the pipe.
    Message,
    /// A mirrored Windows notification (its id in the Action Center).
    Toast(u32),
    /// An AI agent asks for permission. Stays until it is answered or its time is up.
    Ask(u32),
}

/// True when `now` (minutes since midnight) lies in `[start, end)`, wrapping past midnight.
pub fn in_quiet_window(now: u32, start: u32, end: u32) -> bool {
    if start <= end { now >= start && now < end } else { now >= start || now < end }
}

/// How long a peek stays. The "Alerts stay" setting scales every banner (2.5 s = normal), not the HUDs.
fn peek_secs(kind: &PeekKind, cfg: &AppConfig) -> f32 {
    let base = match kind {
        PeekKind::Volume { .. } | PeekKind::Brightness(_) | PeekKind::CapsLock(_) | PeekKind::Mic(_) => return 1.6,
        PeekKind::Ask(_) => return f32::MAX,
        PeekKind::Media | PeekKind::Image => 3.0,
        PeekKind::Water | PeekKind::Task | PeekKind::Timer | PeekKind::LowBattery(_) | PeekKind::DeviceLow(_) => 4.0,
        PeekKind::Copied => 1.8,
        // The battery level lands a second or so after the device connects.
        PeekKind::Bluetooth { connected: true, .. } => 3.5,
        PeekKind::Download | PeekKind::Notice | PeekKind::Info | PeekKind::Message => 3.5,
        PeekKind::Toast(_) | PeekKind::Meeting { .. } => 5.0,
        _ => 2.5,
    };
    base * (cfg.peek_duration_ms as f32 / 2500.0).clamp(0.4, 2.0)
}

/// "3 while you were away" and what they were: "1 meeting, 2 notifications".
fn away_summary(items: &[PeekBanner]) -> (String, String) {
    let mut kinds: Vec<(&str, &str, usize)> = Vec::new();
    for p in items {
        let (one, many) = match p.kind {
            PeekKind::Meeting { .. } => ("meeting", "meetings"),
            PeekKind::Download => ("download", "downloads"),
            PeekKind::LowBattery(_) | PeekKind::DeviceLow(_) => ("low battery", "low batteries"),
            PeekKind::Task | PeekKind::Water => ("reminder", "reminders"),
            PeekKind::Timer => ("timer done", "timers done"),
            _ => ("notification", "notifications"),
        };
        match kinds.iter_mut().find(|k| k.0 == one) {
            Some(k) => k.2 += 1,
            None => kinds.push((one, many, 1)),
        }
    }
    let parts: Vec<String> = kinds.iter().map(|(one, many, n)| format!("{n} {}", if *n == 1 { one } else { many })).collect();
    let sub = parts.join(", ").replace("1 low battery", "low battery");
    (format!("{} while you were away", items.len()), sub)
}

impl PeekKind {
    /// Peeks that answer a user action or warn about power; never silenced by quiet hours.
    pub fn essential(&self) -> bool {
        matches!(
            self,
            PeekKind::Volume { .. } | PeekKind::Brightness(_) | PeekKind::CapsLock(_) | PeekKind::Mic(_) | PeekKind::LowBattery(_) | PeekKind::Media | PeekKind::AudioDevice(_) | PeekKind::Layout | PeekKind::TimerStarted
        )
    }

    /// Alerts that must not get lost: they wait while the island is hidden, open or kept quiet.
    pub fn important(&self) -> bool {
        matches!(
            self,
            Self::Meeting { .. } | Self::Toast(_) | Self::Message | Self::Download | Self::LowBattery(_) | Self::DeviceLow(_) | Self::Water | Self::Task | Self::Timer
        )
    }

    /// Compact single-row HUDs (no subtitle line).
    pub fn is_hud(&self) -> bool {
        matches!(
            self,
            Self::Volume { .. } | Self::Brightness(_) | Self::CapsLock(_) | Self::Mic(_)
        )
    }

    /// Updates replace a peek of the same kind in place; messages line up instead.
    fn same_slot(&self, other: &PeekKind) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
            && !matches!(self, Self::Toast(_) | Self::Info | Self::DeviceLow(_) | Self::Task | Self::Meeting { .. } | Self::Message)
    }

    /// Peeks that may interrupt another one: they answer a key press or warn about power.
    fn urgent(&self) -> bool {
        self.is_hud() || matches!(self, Self::LowBattery(_) | Self::Layout | Self::Copied | Self::Notice)
    }
}

#[derive(Debug, Clone)]
pub struct PeekBanner {
    pub kind: PeekKind,
    pub title: String,
    /// A line break makes the peek one line taller.
    pub subtitle: String,
    pub started_at: Instant,
    pub duration_secs: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct TickOutcome {
    pub needs_timer: bool,
    pub needs_repaint: bool,
}

#[derive(Clone)]
pub struct IslandStateMachine {
    pub state: IslandState,
    pub active_tab: ExpandedTab,
    pub width: SpringValue,
    pub height: SpringValue,
    pub top_offset: SpringValue,
    pub corner_radius: SpringValue,
    pub peek: Option<PeekBanner>,
    /// Peeks waiting for the current one to finish.
    queue: VecDeque<PeekBanner>,
    /// Important alerts that could not show yet, oldest first.
    away: VecDeque<PeekBanner>,
    /// Windows' Do Not Disturb is on (refreshed from the slow timer).
    pub do_not_disturb: bool,
    /// A focus round is running (not its break).
    pub focus_round: bool,
    /// Counts peeks as they appear (drives the optional sound and Narrator).
    pub peek_seq: u32,
    pub pinned_open: bool,
    pub fullscreen_hidden: bool,
    pub manual_hidden: bool,
    pub input_focused: bool,
    pub mascot_mood: MascotMood,
    pub look_x: f32, // -1.0 to 1.0 (relative mouse position)
    pub hover_active: bool,
    /// Width of the collapsed island while a live activity (music, timer) is shown.
    pub live_width: Option<f32>,
    /// The collapsed island shows a two-line lyric and is taller.
    pub live_tall: bool,
    /// Height the expanded panel wants right now (varies per tab: Music is compact).
    pub expanded_h: f32,
    /// While true the owner drives `width.value` itself (text-synced glide) and the spring sits out.
    pub width_glide: bool,
    /// Size of the permission card.
    ask_size: (f32, f32),
    /// A click on the island leads somewhere else right now, so resting on it opens it later.
    pub slow_hover: bool,
    /// Slid out of view until the pointer reaches the screen edge (`Pick::AutoHide`).
    pub tucked: bool,
    /// 0..1, how far the second activity's bubble has come out beside the island.
    pub bubble: SpringValue,
    /// 0..1 crossfade used when switching expanded tabs.
    pub tab_fade: SpringValue,
    /// Fractional tab index the header's sliding highlight is at (springs between tabs).
    pub tab_pos: SpringValue,
    /// Header order (see `AppConfig::tab_order`); `tab_pos` indexes into it.
    pub tab_order: Vec<ExpandedTab>,
    hover_since: Option<Instant>,
    leave_since: Option<Instant>,
    collapse_deadline: Option<Instant>,
    last_interaction: Instant,
    last_step: Instant,
}

impl IslandStateMachine {
    pub fn new(cfg: &AppConfig) -> Self {
        let now = Instant::now();
        let (w, h, top, rad) = Self::collapsed_targets(cfg);
        Self {
            state: IslandState::Collapsed,
            active_tab: ExpandedTab::Today,
            width: SpringValue::new(w),
            height: SpringValue::new(h),
            top_offset: SpringValue::new(top),
            corner_radius: SpringValue::new(rad),
            peek: None,
            queue: Default::default(),
            away: Default::default(),
            do_not_disturb: false,
            focus_round: false,
            peek_seq: 0,
            pinned_open: false,
            fullscreen_hidden: false,
            manual_hidden: false,
            input_focused: false,
            mascot_mood: MascotMood::Awake,
            look_x: 0.0,
            hover_active: false,
            live_width: None,
            live_tall: false,
            expanded_h: cfg.expanded_height,
            width_glide: false,
            ask_size: (0.0, 0.0),
            slow_hover: false,
            tucked: false,
            bubble: SpringValue::new(0.0),
            tab_fade: SpringValue::new(1.0),
            tab_pos: SpringValue::new(0.0),
            tab_order: ExpandedTab::ALL.to_vec(),
            hover_since: None,
            leave_since: None,
            collapse_deadline: None,
            last_interaction: now,
            last_step: now,
        }
    }

    fn collapsed_targets(cfg: &AppConfig) -> (f32, f32, f32, f32) {
        match cfg.style {
            IslandStyle::TopEdge => (cfg.collapsed_width, cfg.collapsed_height, 0.0, cfg.collapsed_height * 0.5 + 2.0),
            IslandStyle::FloatingPill => (
                cfg.collapsed_width,
                cfg.collapsed_height,
                cfg.top_margin_px,
                cfg.collapsed_height * 0.5,
            ),
            IslandStyle::Minimal => (cfg.minimal_width, cfg.minimal_height, 0.0, 6.0),
        }
    }

    pub fn apply_targets(&mut self, cfg: &AppConfig) {
        match self.state {
            IslandState::Hidden | IslandState::Collapsed => {
                let (mut w, mut h, top, rad) = Self::collapsed_targets(cfg);
                if let (Some(lw), true) = (self.live_width, cfg.style != IslandStyle::Minimal) {
                    w = w.max(lw);
                }
                if self.live_tall && cfg.style != IslandStyle::Minimal {
                    h += 16.0;
                }
                if self.state == IslandState::Collapsed && self.hover_active {
                    w += 10.0;
                    h += 3.0;
                }
                self.width.set_target(w);
                self.height.set_target(h);
                self.top_offset.set_target(top);
                self.corner_radius.set_target(rad);
                if self.is_line(cfg) {
                    self.width.set_target(cfg.minimal_width);
                    self.height.set_target(LINE_H);
                    self.top_offset.set_target(0.0);
                    self.corner_radius.set_target(LINE_H);
                } else if self.state == IslandState::Collapsed && self.tucked {
                    self.top_offset.set_target(-(h + 14.0));
                }
            }
            IslandState::Peek => {
                let top = if cfg.style == IslandStyle::FloatingPill {
                    cfg.top_margin_px
                } else {
                    0.0
                };
                let hud = self.peek.as_ref().map(|p| p.kind.is_hud()).unwrap_or(false);
                if hud {
                    self.width.set_target((cfg.collapsed_width.max(self.live_width.unwrap_or(0.0)) + 96.0).min(cfg.expanded_width));
                    self.height.set_target(cfg.collapsed_height + 8.0);
                    self.corner_radius.set_target(16.0);
                } else if self.asking().is_some() {
                    self.width.set_target(self.ask_size.0);
                    self.height.set_target(self.ask_size.1);
                    self.corner_radius.set_target(26.0);
                } else {
                    self.width.set_target(cfg.peek_width);
                    let more = self.peek.as_ref().map_or(0, |p| p.subtitle.matches('\n').count());
                    self.height.set_target(cfg.peek_height + 17.0 * more as f32);
                    self.corner_radius.set_target(24.0);
                }
                self.top_offset.set_target(top);
            }
            IslandState::Expanded => {
                let top = if cfg.style == IslandStyle::FloatingPill {
                    cfg.top_margin_px
                } else {
                    0.0
                };
                self.width.set_target(cfg.expanded_width);
                self.height.set_target(self.expanded_h);
                self.top_offset.set_target(top);
                self.corner_radius.set_target(34.0);
            }
        }
    }

    /// Hidden by auto-hide, with a line left on the screen edge.
    pub fn is_line(&self, cfg: &AppConfig) -> bool {
        self.tucked && self.state == IslandState::Collapsed && cfg.on(Flag::HideLine)
    }

    /// Hidden by auto-hide, nothing left to draw.
    pub fn is_away(&self, cfg: &AppConfig) -> bool {
        self.tucked
            && self.state == IslandState::Collapsed
            && !cfg.on(Flag::HideLine)
            && !self.top_offset.is_moving()
    }

    pub fn set_tucked(&mut self, tucked: bool, cfg: &AppConfig) {
        if self.tucked != tucked {
            self.tucked = tucked;
            // The pointer that called it back has only just met the island.
            self.hover_since = self.hover_since.map(|_| Instant::now());
            self.apply_targets(cfg);
        }
    }

    pub fn set_bubble(&mut self, out: bool) {
        self.bubble.set_target(if out { 1.0 } else { 0.0 });
    }

    /// Changes the panel height the expanded state aims for; springs there smoothly.
    pub fn set_expanded_height(&mut self, h: f32, cfg: &AppConfig) {
        if (self.expanded_h - h).abs() > 0.01 {
            self.expanded_h = h;
            self.apply_targets(cfg);
        }
    }

    pub fn set_live_tall(&mut self, t: bool, cfg: &AppConfig) {
        if self.live_tall != t {
            self.live_tall = t;
            self.apply_targets(cfg);
        }
    }

    pub fn set_live_width(&mut self, w: Option<f32>, cfg: &AppConfig) {
        if self.live_width != w {
            self.live_width = w;
            self.apply_targets(cfg);
        }
    }

    pub fn collapse(&mut self, cfg: &AppConfig) {
        self.state = if self.fullscreen_hidden || self.manual_hidden {
            IslandState::Hidden
        } else {
            IslandState::Collapsed
        };
        self.peek = None;
        self.put_queue_away();
        self.hover_since = None;
        self.leave_since = None;
        self.collapse_deadline = None;
        self.last_interaction = Instant::now();
        self.apply_targets(cfg);
    }

    pub fn expand(&mut self, tab: ExpandedTab, cfg: &AppConfig) {
        if self.fullscreen_hidden || self.manual_hidden {
            return;
        }
        if self.state == IslandState::Expanded && self.active_tab != tab {
            // Crossfade the body when switching tabs.
            self.tab_fade.value = 0.0;
            self.tab_fade.velocity = 0.0;
            self.tab_fade.set_target(1.0);
        }
        if let Some(i) = self.tab_order.iter().position(|t| *t == tab) {
            self.tab_pos.set_target(i as f32);
        }
        self.state = IslandState::Expanded;
        self.active_tab = tab;
        self.peek = None;
        self.put_queue_away();
        self.hover_since = None;
        self.leave_since = None;
        self.collapse_deadline = None;
        self.last_interaction = Instant::now();
        self.mascot_mood = MascotMood::Wave;
        self.apply_targets(cfg);
    }

    pub fn toggle_expand(&mut self, cfg: &AppConfig) {
        if self.state == IslandState::Expanded {
            self.pinned_open = false;
            self.collapse(cfg);
        } else if self.state != IslandState::Hidden {
            self.expand(self.active_tab, cfg);
        }
    }

    /// Alerts still waiting for their turn are not lost when the queue has to go.
    fn put_queue_away(&mut self) {
        while let Some(p) = self.queue.pop_front() {
            self.put_away(p);
        }
    }

    fn put_away(&mut self, p: PeekBanner) {
        if !p.kind.important() {
            return;
        }
        // One water reminder or battery warning says it all; the latest wins.
        if matches!(p.kind, PeekKind::Water | PeekKind::LowBattery(_)) {
            self.away.retain(|o| !o.kind.same_slot(&p.kind));
        }
        if self.away.len() >= AWAY_MAX {
            self.away.pop_front();
        }
        self.away.push_back(p);
    }

    /// Shows what arrived while the island was hidden, open or kept quiet: a single alert as it
    /// was, several as one "3 while you were away".
    fn replay_away(&mut self, cfg: &AppConfig) {
        if self.away.iter().all(|p| self.silenced(&p.kind, cfg)) {
            return;
        }
        let (hold, mut show): (VecDeque<_>, VecDeque<_>) =
            std::mem::take(&mut self.away).into_iter().partition(|p| self.silenced(&p.kind, cfg));
        self.away = hold;
        let banner = if show.len() == 1 {
            show.pop_front()
        } else {
            let (title, sub) = away_summary(show.make_contiguous());
            Some(PeekBanner { kind: PeekKind::Message, title, subtitle: sub, started_at: Instant::now(), duration_secs: peek_secs(&PeekKind::Message, cfg) })
        };
        if let Some(mut p) = banner {
            if let PeekKind::Meeting { start, .. } = p.kind {
                p.subtitle = crate::util::meeting_when(start, crate::util::local_epoch_now());
            }
            self.present(p, cfg);
        }
    }

    /// Adds the battery level to a connect alert that is on screen or waiting.
    pub fn bluetooth_level(&mut self, name: &str, pct: u8) {
        for p in self.peek.iter_mut().chain(self.queue.iter_mut()) {
            if let PeekKind::Bluetooth { connected: true, level } = &mut p.kind {
                if p.subtitle == name {
                    *level = Some(pct);
                }
            }
        }
    }

    /// Forgets held low-battery warnings for devices that left or were charged since.
    pub fn check_device_warnings(&mut self, still_low: impl Fn(&str) -> bool) {
        let keep = |p: &PeekBanner| !matches!(p.kind, PeekKind::DeviceLow(_)) || still_low(&p.subtitle);
        self.away.retain(keep);
        self.queue.retain(keep);
    }

    /// Notifications that were dealt with on the list need no alert any more.
    pub fn drop_toasts(&mut self, seen: impl Fn(u32) -> bool) {
        let keep = |p: &PeekBanner| !matches!(p.kind, PeekKind::Toast(id) if seen(id));
        self.away.retain(keep);
        self.queue.retain(keep);
    }

    /// Kept quiet by Windows' Do Not Disturb, a focus round or quiet hours.
    pub fn silenced(&self, kind: &PeekKind, cfg: &AppConfig) -> bool {
        if kind.essential() {
            return false;
        }
        // Like Windows itself, let through the alarms people set themselves.
        let focused = self.focus_round && cfg.on(Flag::FocusQuiet);
        if (self.do_not_disturb || focused) && !matches!(kind, PeekKind::Timer | PeekKind::Task) {
            return true;
        }
        let t = crate::util::local_now();
        cfg.quiet_hours && in_quiet_window(t.wHour as u32 * 60 + t.wMinute as u32, cfg.quiet_from as u32, cfg.quiet_to as u32)
    }

    /// Shows a transient peek. A peek of the same kind that is already visible
    /// is updated in place (e.g. holding the volume key) instead of re-animating.
    /// Important ones that can't show now are kept for later. False when it was dropped.
    pub fn show_peek(
        &mut self,
        kind: PeekKind,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        cfg: &AppConfig,
    ) -> bool {
        if !cfg.power_alerts && matches!(kind, PeekKind::Charging { .. }) {
            return false;
        }
        if !cfg.reminder_alerts && matches!(kind, PeekKind::Water | PeekKind::Task | PeekKind::Timer) {
            return false;
        }
        if !cfg.key_alerts && matches!(kind, PeekKind::CapsLock(_) | PeekKind::Layout) {
            return false;
        }
        if matches!(kind, PeekKind::Charging { plugged: true, .. }) {
            self.away.retain(|p| !matches!(p.kind, PeekKind::LowBattery(_)));
        }
        let now = Instant::now();
        let duration_secs = peek_secs(&kind, cfg);
        let cant_show = self.fullscreen_hidden || self.manual_hidden || self.state == IslandState::Expanded;
        if cant_show || self.silenced(&kind, cfg) {
            let keep = kind.important();
            self.put_away(PeekBanner { kind, title: title.into(), subtitle: subtitle.into(), started_at: now, duration_secs });
            return keep;
        }
        if self.asking().is_some() {
            // Nothing may push the card away, or change it under the pointer.
            let keep = kind.important() || !kind.urgent();
            if keep {
                self.queue_up(PeekBanner { kind, title: title.into(), subtitle: subtitle.into(), started_at: now, duration_secs });
            }
            return keep;
        }
        if let (IslandState::Peek, Some(p)) = (self.state, self.peek.as_mut()) {
            if p.kind.same_slot(&kind) {
                p.kind = kind;
                p.title = title.into();
                p.subtitle = subtitle.into();
                p.started_at = now;
                p.duration_secs = duration_secs;
                self.last_interaction = now;
                return true;
            }
        }
        let banner = PeekBanner {
            kind,
            title: title.into(),
            subtitle: subtitle.into(),
            started_at: now,
            duration_secs,
        };
        if self.state == IslandState::Peek {
            if let Some(cur) = self.peek.take() {
                if !banner.kind.urgent() {
                    // Let the one on screen finish; drop the oldest waiting one when too many pile up.
                    self.peek = Some(cur);
                    self.queue_up(banner);
                    return true;
                }
                if !cur.kind.urgent() {
                    self.queue.push_front(cur);
                }
            }
        }
        self.present(banner, cfg);
        true
    }

    fn queue_up(&mut self, p: PeekBanner) {
        if self.queue.len() >= PEEK_QUEUE {
            self.queue.pop_front();
        }
        self.queue.push_back(p);
    }

    /// The permission request on screen.
    pub fn asking(&self) -> Option<u32> {
        match self.peek.as_ref().map(|p| &p.kind) {
            Some(PeekKind::Ask(id)) if self.state == IslandState::Peek => Some(*id),
            _ => None,
        }
    }

    /// Shows a permission request in place of whatever peek there is, which comes back after it.
    pub fn show_ask(&mut self, id: u32, title: String, subtitle: String, size: (f32, f32), cfg: &AppConfig) {
        if self.state == IslandState::Peek && self.asking().is_none() {
            if let Some(p) = self.peek.take().filter(|p| !p.kind.urgent()) {
                self.queue.push_front(p);
            }
        }
        self.ask_size = size;
        let duration_secs = peek_secs(&PeekKind::Ask(id), cfg);
        self.present(PeekBanner { kind: PeekKind::Ask(id), title, subtitle, started_at: Instant::now(), duration_secs }, cfg);
    }

    fn present(&mut self, mut p: PeekBanner, cfg: &AppConfig) {
        p.started_at = Instant::now();
        self.last_interaction = p.started_at;
        self.state = IslandState::Peek;
        self.peek = Some(p);
        self.peek_seq = self.peek_seq.wrapping_add(1);
        self.apply_targets(cfg);
    }

    /// Ends the current peek: the next waiting one takes its place, else the island collapses.
    pub fn dismiss_peek(&mut self, cfg: &AppConfig) {
        match self.queue.pop_front() {
            Some(next) => self.present(next, cfg),
            None => self.collapse(cfg),
        }
    }

    /// Number of peeks waiting behind the current one.
    pub fn waiting(&self) -> usize {
        self.queue.len()
    }

    /// Applies a new header order and keeps the highlight on the active tab.
    pub fn set_tab_order(&mut self, order: &[u8]) {
        let o = ExpandedTab::ordered(order);
        if o.len() == ExpandedTab::ALL.len() {
            self.tab_order = o;
            if let Some(i) = self.tab_order.iter().position(|t| *t == self.active_tab) {
                self.tab_pos.set_target(i as f32);
            }
        }
    }

    /// Keeps a peek open while the pointer rests on it.
    pub fn hold_peek(&mut self) {
        if let Some(p) = self.peek.as_mut() {
            p.started_at = Instant::now();
        }
    }

    pub fn toggle_manual_hide(&mut self, cfg: &AppConfig) {
        self.manual_hidden = !self.manual_hidden;
        self.state = if self.manual_hidden || self.fullscreen_hidden {
            IslandState::Hidden
        } else {
            IslandState::Collapsed
        };
        self.peek = None;
        self.put_queue_away();
        self.apply_targets(cfg);
    }

    pub fn set_fullscreen_hidden(&mut self, hidden: bool, cfg: &AppConfig) {
        if self.fullscreen_hidden == hidden {
            return;
        }
        self.fullscreen_hidden = hidden;
        self.state = if hidden || self.manual_hidden {
            IslandState::Hidden
        } else {
            IslandState::Collapsed
        };
        self.peek = None;
        self.put_queue_away();
        self.apply_targets(cfg);
    }

    pub fn on_hover_change(&mut self, hovering: bool, cfg: &AppConfig) {
        self.hover_active = hovering;
        let now = Instant::now();
        if hovering {
            self.leave_since = None;
            self.collapse_deadline = None;
            if self.state == IslandState::Collapsed && self.hover_since.is_none() {
                self.hover_since = Some(now);
            }
            self.mascot_mood = MascotMood::Wave;
        } else {
            self.hover_since = None;
            if self.state == IslandState::Expanded
                && !self.input_focused
                && !self.pinned_open
                && self.leave_since.is_none()
            {
                self.leave_since = Some(now);
            }
            if self.state == IslandState::Collapsed {
                self.mascot_mood = MascotMood::Awake;
            }
        }
        self.apply_targets(cfg);
        self.last_interaction = now;
    }

    /// Collapses the expanded panel after `grace` unless the pointer arrives first.
    pub fn arm_auto_collapse(&mut self, grace: std::time::Duration) {
        if self.state != IslandState::Expanded || self.pinned_open || self.hover_active {
            return;
        }
        self.collapse_deadline = Some(Instant::now() + grace);
    }

    /// Restarts the hover-to-open timer: called while the pointer is still moving
    /// fast, so a quick pass across the top edge doesn't pop the panel open.
    pub fn restart_hover_dwell(&mut self) {
        if self.state == IslandState::Collapsed && self.hover_since.is_some() {
            self.hover_since = Some(Instant::now());
        }
    }

    pub fn update_cursor_look(&mut self, cursor_x: f32, island_center_x: f32) {
        let diff = ((cursor_x - island_center_x) / 90.0).clamp(-1.0, 1.0);
        self.look_x += (diff - self.look_x) * 0.35;
    }

    pub fn update_mascot_idle(&mut self, cfg: &AppConfig, has_live_activity: bool) {
        if !cfg.shows(crate::modules::slots::Slot::Eyes) || has_live_activity || self.state != IslandState::Collapsed {
            self.mascot_mood = MascotMood::Awake;
            return;
        }
        if self.hover_active {
            self.mascot_mood = MascotMood::Wave;
            return;
        }
        let idle = self.last_interaction.elapsed().as_secs();
        if idle >= cfg.mascot_idle_secs {
            self.mascot_mood = MascotMood::Doze;
        } else {
            let elapsed_f = self.last_interaction.elapsed().as_secs_f32();
            // Natural blink cycle: blinks every 3.6s for 0.18s
            if (elapsed_f % 3.6) < 0.18 {
                self.mascot_mood = MascotMood::Blink;
            } else {
                self.mascot_mood = MascotMood::Awake;
            }
        }
    }

    pub fn tick(&mut self, cfg: &AppConfig) -> TickOutcome {
        let now = Instant::now();
        let dt = now
            .duration_since(self.last_step)
            .as_secs_f32()
            .clamp(0.001, 0.05);
        self.last_step = now;
        let mut changed = false;

        if self.state == IslandState::Collapsed && !self.away.is_empty() {
            self.replay_away(cfg);
        }
        if self.state == IslandState::Peek {
            if self.hover_active {
                self.hold_peek();
            }
            if let Some(p) = &self.peek {
                if now.duration_since(p.started_at).as_secs_f32() >= p.duration_secs {
                    self.dismiss_peek(cfg);
                    changed = true;
                }
            }
        }

        if self.state == IslandState::Collapsed && self.hover_active && !cfg.open_click && !self.tucked {
            if let Some(since) = self.hover_since {
                let wait = if self.slow_hover { cfg.hover_expand_delay_ms.max(900) } else { cfg.hover_expand_delay_ms };
                if now.duration_since(since).as_millis() as u64 >= wait {
                    self.expand(self.active_tab, cfg);
                    changed = true;
                }
            }
        } else if self.state == IslandState::Expanded
            && !self.hover_active
            && !self.input_focused
            && !self.pinned_open
        {
            let left = self.leave_since.is_some_and(|since| {
                now.duration_since(since).as_millis() as u64 >= cfg.hover_collapse_delay_ms
            });
            let deadline = self.collapse_deadline.is_some_and(|d| now >= d);
            if left || deadline {
                self.collapse_deadline = None;
                self.collapse(cfg);
                changed = true;
            }
        }

        let motion = cfg.pick(Pick::Motion);
        let mw = if self.width_glide { false } else { self.width.step(dt, motion) };
        let mh = self.height.step(dt, motion);
        let mt = self.top_offset.step(dt, motion);
        let mr = self.corner_radius.step(dt, motion);
        let mf = self.tab_fade.step(dt, 1);
        let mp = self.tab_pos.step(dt, motion & 2);
        let mb = self.bubble.step(dt, motion);
        let anim = mw || mh || mt || mr || mf || mp || mb;
        let pending = self.hover_since.is_some()
            || self.leave_since.is_some()
            || self.collapse_deadline.is_some()
            || self.state == IslandState::Peek;

        TickOutcome {
            needs_timer: anim || pending,
            // A settled peek is static (HUD values repaint explicitly when they change),
            // so it only needs the timer for its expiry, not a repaint every frame.
            needs_repaint: anim || changed,
        }
    }
}

#[cfg(test)]
mod motion_tests {
    use super::SpringValue;
    #[test]
    fn reduced_motion_snaps() {
        let mut s = SpringValue::new(0.0);
        s.set_target(100.0);
        assert!(!s.step_motion(0.016, 0, true));
        assert_eq!(s.value, 100.0);
        let mut m = SpringValue::new(0.0);
        m.set_target(100.0);
        assert!(m.step_motion(0.016, 0, false));
        assert!(m.value < 100.0);
    }

    #[test]
    fn calm_never_overshoots_and_all_presets_settle() {
        for (motion, hz) in [(0u8, 60.0), (0, 144.0), (1, 60.0), (1, 144.0), (2, 60.0), (2, 144.0), (2, 30.0)] {
            let mut s = SpringValue::new(214.0);
            s.set_target(620.0);
            let (mut top, mut t) = (0.0f32, 0.0);
            while s.step_motion(1.0 / hz, motion, false) {
                top = top.max(s.value);
                t += 1.0 / hz;
                assert!(t < 1.0, "motion {motion} at {hz} Hz does not settle");
            }
            assert_eq!(s.value, 620.0);
            assert_eq!(top > 620.5, motion == 0 || motion == 1, "motion {motion} at {hz} Hz reached {top}");
        }
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;

    fn machine() -> (IslandStateMachine, AppConfig) {
        let cfg = AppConfig::default();
        (IslandStateMachine::new(&cfg), cfg)
    }

    fn settle(sm: &mut IslandStateMachine) {
        for v in [&mut sm.width, &mut sm.height, &mut sm.top_offset, &mut sm.corner_radius] {
            (v.value, v.velocity) = (v.target, 0.0);
        }
    }

    #[test]
    fn a_tucked_island_leaves_but_alerts_still_show() {
        let (mut sm, mut cfg) = machine();
        sm.set_tucked(true, &cfg);
        assert!(!sm.is_away(&cfg), "still sliding out");
        settle(&mut sm);
        assert!(sm.is_away(&cfg) && sm.top_offset.value < -cfg.collapsed_height);
        assert!(sm.show_peek(PeekKind::Message, "hi", "", &cfg));
        assert!(!sm.is_away(&cfg));
        assert_eq!(sm.top_offset.target, 0.0);
        sm.dismiss_peek(&cfg);
        settle(&mut sm);
        assert!(sm.is_away(&cfg));
        sm.expand(ExpandedTab::Today, &cfg);
        assert_eq!((sm.state, sm.top_offset.target), (IslandState::Expanded, 0.0));
        sm.collapse(&cfg);
        cfg.set_flag(Flag::HideLine, true);
        sm.apply_targets(&cfg);
        settle(&mut sm);
        assert!(sm.is_line(&cfg) && !sm.is_away(&cfg));
        assert_eq!((sm.top_offset.value, sm.height.value), (0.0, LINE_H));
        sm.set_tucked(false, &cfg);
        assert_eq!(sm.height.target, cfg.collapsed_height);
    }

    fn title(sm: &IslandStateMachine) -> &str {
        sm.peek.as_ref().map(|p| p.title.as_str()).unwrap_or("")
    }

    #[test]
    fn messages_wait_their_turn() {
        let (mut sm, cfg) = machine();
        for t in ["a", "b", "c"] {
            sm.show_peek(PeekKind::Toast(1), t, "", &cfg);
        }
        assert_eq!((title(&sm), sm.waiting()), ("a", 2));
        sm.dismiss_peek(&cfg);
        assert_eq!(title(&sm), "b");
        sm.dismiss_peek(&cfg);
        sm.dismiss_peek(&cfg);
        assert_eq!(sm.state, IslandState::Collapsed);
    }

    #[test]
    fn nothing_pushes_a_permission_request_away() {
        let (mut sm, cfg) = machine();
        sm.show_peek(PeekKind::Toast(1), "msg", "", &cfg);
        sm.show_ask(7, "Claude Code wants to use Bash".into(), String::new(), (460.0, 180.0), &cfg);
        assert_eq!((sm.asking(), sm.waiting(), sm.height.target), (Some(7), 1, 180.0));
        assert!(!sm.show_peek(PeekKind::Volume { level: 0.5, muted: false }, "Volume", "", &cfg));
        assert!(sm.show_peek(PeekKind::LowBattery(5), "Low battery", "", &cfg));
        assert_eq!((sm.asking(), sm.waiting()), (Some(7), 2));
        // The next request takes the card over; the others still wait.
        sm.show_ask(8, "Next".into(), String::new(), (460.0, 150.0), &cfg);
        assert_eq!((sm.asking(), sm.waiting(), sm.height.target), (Some(8), 2, 150.0));
        sm.dismiss_peek(&cfg);
        assert_eq!((title(&sm), sm.asking()), ("msg", None));
        sm.show_ask(9, "Again".into(), String::new(), (460.0, 150.0), &cfg);
        sm.expand(ExpandedTab::Today, &cfg);
        assert_eq!(sm.asking(), None);
    }

    #[test]
    fn hud_interrupts_and_the_message_returns() {
        let (mut sm, cfg) = machine();
        sm.show_peek(PeekKind::Toast(1), "msg", "", &cfg);
        for level in [0.3, 0.4] {
            sm.show_peek(PeekKind::Volume { level, muted: false }, "Volume", "", &cfg);
        }
        assert_eq!((title(&sm), sm.waiting()), ("Volume", 1));
        sm.dismiss_peek(&cfg);
        assert_eq!(title(&sm), "msg");
    }

    #[test]
    fn queue_is_bounded_and_cleared_by_opening() {
        let (mut sm, cfg) = machine();
        for i in 0..20 {
            sm.show_peek(PeekKind::Toast(i), i.to_string(), "", &cfg);
        }
        assert_eq!(sm.waiting(), PEEK_QUEUE);
        sm.expand(ExpandedTab::Today, &cfg);
        assert_eq!(sm.waiting(), 0);
    }
}

#[cfg(test)]
mod quiet_tests {
    use super::*;
    #[test]
    fn window_wraps_midnight() {
        assert!(in_quiet_window(23 * 60, 22 * 60, 7 * 60));
        assert!(in_quiet_window(3 * 60, 22 * 60, 7 * 60));
        assert!(!in_quiet_window(12 * 60, 22 * 60, 7 * 60));
        assert!(!in_quiet_window(7 * 60, 22 * 60, 7 * 60));
        assert!(in_quiet_window(60, 0, 120));
    }
    #[test]
    fn a_focus_round_keeps_messages_for_later() {
        let mut cfg = AppConfig::default();
        let mut sm = IslandStateMachine::new(&cfg);
        sm.focus_round = true;
        assert!(sm.silenced(&PeekKind::Message, &cfg));
        for kind in [PeekKind::Timer, PeekKind::Task, PeekKind::LowBattery(5)] {
            assert!(!sm.silenced(&kind, &cfg), "{kind:?}");
        }
        cfg.set_flag(Flag::FocusQuiet, false);
        assert!(!sm.silenced(&PeekKind::Message, &cfg));
    }
    #[test]
    fn essentials() {
        assert!(PeekKind::LowBattery(5).essential());
        assert!(!PeekKind::Water.essential());
    }
}

#[cfg(test)]
mod collapse_tests {
    use super::*;

    #[test]
    fn an_old_auto_collapse_does_not_close_the_next_open() {
        let cfg = AppConfig::default();
        let mut sm = IslandStateMachine::new(&cfg);
        sm.expand(ExpandedTab::Today, &cfg);
        sm.arm_auto_collapse(std::time::Duration::ZERO);
        sm.collapse(&cfg);
        sm.expand(ExpandedTab::Today, &cfg);
        sm.tick(&cfg);
        assert_eq!(sm.state, IslandState::Expanded);
    }
}

#[cfg(test)]
mod away_tests {
    use super::*;

    #[test]
    fn notifications_seen_on_the_list_are_not_announced_again() {
        let cfg = AppConfig::default();
        let mut sm = IslandStateMachine::new(&cfg);
        sm.expand(ExpandedTab::Today, &cfg);
        for id in 1..=3 {
            sm.show_peek(PeekKind::Toast(id), "t", "", &cfg);
        }
        assert_eq!(sm.away.len(), 3);
        sm.drop_toasts(|id| id == 2);
        assert_eq!(sm.away.len(), 2);
        sm.drop_toasts(|_| true);
        assert!(sm.away.is_empty());
    }

    fn machine() -> (IslandStateMachine, AppConfig) {
        let cfg = AppConfig::default();
        (IslandStateMachine::new(&cfg), cfg)
    }

    fn shown(sm: &IslandStateMachine) -> (&str, &str) {
        sm.peek.as_ref().map(|p| (p.title.as_str(), p.subtitle.as_str())).unwrap_or(("", ""))
    }

    #[test]
    fn a_held_device_warning_is_dropped_once_it_no_longer_holds() {
        let (mut sm, cfg) = machine();
        sm.expand(ExpandedTab::Today, &cfg);
        sm.show_peek(PeekKind::DeviceLow(18), "Low battery", "Buds", &cfg);
        sm.show_peek(PeekKind::DeviceLow(15), "Low battery", "Mouse", &cfg);
        sm.check_device_warnings(|name| name == "Mouse");
        sm.collapse(&cfg);
        sm.tick(&cfg);
        assert_eq!(shown(&sm), ("Low battery", "Mouse"));
    }

    #[test]
    fn do_not_disturb_holds_a_device_warning() {
        let (mut sm, cfg) = machine();
        sm.do_not_disturb = true;
        sm.show_peek(PeekKind::DeviceLow(18), "Low battery", "Buds", &cfg);
        assert!(sm.peek.is_none());
        sm.do_not_disturb = false;
        sm.tick(&cfg);
        assert_eq!(shown(&sm), ("Low battery", "Buds"));
    }

    #[test]
    fn the_level_joins_the_right_connect_alert() {
        let (mut sm, cfg) = machine();
        let on = PeekKind::Bluetooth { connected: true, level: None };
        sm.show_peek(on.clone(), "Bluetooth connected", "Buds", &cfg);
        sm.bluetooth_level("Mouse", 40);
        assert_eq!(sm.peek.as_ref().unwrap().kind, on);
        sm.bluetooth_level("Buds", 80);
        assert_eq!(sm.peek.as_ref().unwrap().kind, PeekKind::Bluetooth { connected: true, level: Some(80) });
    }

    #[test]
    fn an_important_alert_waits_until_the_panel_closes() {
        let (mut sm, cfg) = machine();
        sm.expand(ExpandedTab::Today, &cfg);
        sm.show_peek(PeekKind::LowBattery(9), "Low battery", "9%", &cfg);
        assert_eq!(sm.state, IslandState::Expanded);
        sm.collapse(&cfg);
        sm.tick(&cfg);
        assert_eq!(shown(&sm), ("Low battery", "9%"));
    }

    #[test]
    fn alerts_from_a_hidden_stretch_come_back_as_one() {
        let (mut sm, cfg) = machine();
        sm.set_fullscreen_hidden(true, &cfg);
        sm.show_peek(PeekKind::Toast(1), "Sam", "hi", &cfg);
        sm.show_peek(PeekKind::Toast(2), "Alex", "hello", &cfg);
        sm.show_peek(PeekKind::Download, "Download complete", "a.zip", &cfg);
        sm.show_peek(PeekKind::Usb(true), "USB stick", "", &cfg);
        sm.tick(&cfg);
        assert_eq!(sm.state, IslandState::Hidden);
        sm.set_fullscreen_hidden(false, &cfg);
        sm.tick(&cfg);
        assert_eq!(shown(&sm).0, "3 while you were away");
        assert_eq!(sm.waiting(), 0);
    }

    #[test]
    fn opening_the_panel_keeps_what_was_still_waiting() {
        let (mut sm, cfg) = machine();
        for t in ["a", "b", "c"] {
            sm.show_peek(PeekKind::Toast(1), t, "", &cfg);
        }
        sm.expand(ExpandedTab::Today, &cfg);
        sm.collapse(&cfg);
        sm.tick(&cfg);
        assert_eq!(shown(&sm).0, "2 while you were away");
    }

    #[test]
    fn do_not_disturb_works_without_quiet_hours() {
        let (mut sm, mut cfg) = machine();
        cfg.quiet_hours = false;
        sm.do_not_disturb = true;
        sm.show_peek(PeekKind::Toast(1), "Sam", "hi", &cfg);
        sm.tick(&cfg);
        assert_eq!(sm.state, IslandState::Collapsed);
        // An alarm the user set still comes through, and the rest shows once it is over.
        sm.show_peek(PeekKind::Timer, "Tea", "", &cfg);
        assert_eq!(shown(&sm).0, "Tea");
        sm.dismiss_peek(&cfg);
        sm.do_not_disturb = false;
        sm.tick(&cfg);
        assert_eq!(shown(&sm).0, "Sam");
    }
}
