
use std::time::Instant;

use crate::config::{AppConfig, NotchStyle};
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
pub enum NotchState {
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
}

impl ExpandedTab {
    /// Tabs shown in the header, in order (Settings lives behind the gear).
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

    pub fn step(&mut self, dt: f32, fast: bool) -> bool {
        self.step_motion(dt, fast, REDUCED_MOTION.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// `reduced` (Windows "animation effects" off) jumps straight to the target.
    pub fn step_motion(&mut self, dt: f32, fast: bool, reduced: bool) -> bool {
        if reduced {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        let dt = dt.clamp(0.001, 0.05);
        let (stiffness, damping) = if fast {
            (540.0_f32, 40.0_f32)
        } else {
            // Slightly under-damped (zeta ~0.78): a subtle settle-bounce like iOS.
            (380.0_f32, 30.0_f32)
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

/// What a transient peek is about; drives its icon, size and layout.
#[derive(Debug, Clone, PartialEq)]
pub enum PeekKind {
    Media,
    Volume { level: f32, muted: bool },
    Brightness(f32),
    Charging { pct: u8, plugged: bool },
    LowBattery(u8),
    CapsLock(bool),
    Layout,
    Water,
    Task,
    Timer,
    /// Default audio output changed; true when it looks like headphones.
    AudioDevice(bool),
    /// A download finished (the file was added to the shelf).
    Download,
    /// An image landed on the clipboard (e.g. a Win+Shift+S snip).
    Image,
    /// A USB device was plugged in (true) or removed (false).
    Usb(bool),
    /// A Bluetooth device connected (true) or disconnected (false).
    Bluetooth(bool),
    /// Wi-Fi / Ethernet / VPN came up or went down.
    Network { kind: NetKind, up: bool },
    /// Something was copied to the clipboard (command bar results).
    Copied,
    /// A command could not be carried out.
    Notice,
}

/// True when `now` (minutes since midnight) lies in `[start, end)`, wrapping past midnight.
/// Windows Focus Assist / Do Not Disturb is on (refreshed from the slow timer).
pub static FOCUS_ASSIST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn in_quiet_window(now: u32, start: u32, end: u32) -> bool {
    if start <= end { now >= start && now < end } else { now >= start || now < end }
}

/// Quiet-hours presets as (start, end) minutes since midnight.
pub fn quiet_bounds(window: u8) -> (u32, u32) {
    match window {
        1 => (23 * 60, 8 * 60),
        2 => (0, 6 * 60),
        _ => (22 * 60, 7 * 60),
    }
}

impl PeekKind {
    /// Peeks that answer a user action or warn about power; never silenced by quiet hours.
    pub fn essential(&self) -> bool {
        matches!(
            self,
            PeekKind::Volume { .. } | PeekKind::Brightness(_) | PeekKind::CapsLock(_) | PeekKind::LowBattery(_) | PeekKind::Media | PeekKind::AudioDevice(_) | PeekKind::Layout
        )
    }

    /// Compact single-row HUDs (no subtitle line).
    pub fn is_hud(&self) -> bool {
        matches!(
            self,
            Self::Volume { .. } | Self::Brightness(_) | Self::CapsLock(_)
        )
    }

    fn same_slot(&self, other: &PeekKind) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

#[derive(Debug, Clone)]
pub struct PeekBanner {
    pub kind: PeekKind,
    pub title: String,
    pub subtitle: String,
    pub started_at: Instant,
    pub duration_secs: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct TickOutcome {
    pub needs_timer: bool,
    pub needs_repaint: bool,
}

pub struct NotchStateMachine {
    pub state: NotchState,
    pub active_tab: ExpandedTab,
    pub width: SpringValue,
    pub height: SpringValue,
    pub top_offset: SpringValue,
    pub corner_radius: SpringValue,
    pub peek: Option<PeekBanner>,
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

impl NotchStateMachine {
    pub fn new(cfg: &AppConfig) -> Self {
        let now = Instant::now();
        let (w, h, top, rad) = Self::collapsed_targets(cfg);
        Self {
            state: NotchState::Collapsed,
            active_tab: ExpandedTab::Today,
            width: SpringValue::new(w),
            height: SpringValue::new(h),
            top_offset: SpringValue::new(top),
            corner_radius: SpringValue::new(rad),
            peek: None,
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
            NotchStyle::TopEdge => (cfg.collapsed_width, cfg.collapsed_height, 0.0, cfg.collapsed_height * 0.5 + 2.0),
            NotchStyle::FloatingPill => (
                cfg.collapsed_width,
                cfg.collapsed_height,
                cfg.top_margin_px,
                cfg.collapsed_height * 0.5,
            ),
            NotchStyle::Minimal => (cfg.minimal_width, cfg.minimal_height, 0.0, 6.0),
        }
    }

    pub fn apply_targets(&mut self, cfg: &AppConfig) {
        match self.state {
            NotchState::Hidden | NotchState::Collapsed => {
                let (mut w, mut h, top, rad) = Self::collapsed_targets(cfg);
                if let (Some(lw), true) = (self.live_width, cfg.style != NotchStyle::Minimal) {
                    w = w.max(lw);
                }
                if self.live_tall && cfg.style != NotchStyle::Minimal {
                    h += 16.0;
                }
                if self.state == NotchState::Collapsed && self.hover_active {
                    w += 10.0;
                    h += 3.0;
                }
                self.width.set_target(w);
                self.height.set_target(h);
                self.top_offset.set_target(top);
                self.corner_radius.set_target(rad);
            }
            NotchState::Peek => {
                let top = if cfg.style == NotchStyle::FloatingPill {
                    cfg.top_margin_px
                } else {
                    0.0
                };
                let hud = self.peek.as_ref().map(|p| p.kind.is_hud()).unwrap_or(false);
                if hud {
                    self.width.set_target((cfg.collapsed_width.max(self.live_width.unwrap_or(0.0)) + 96.0).min(cfg.expanded_width));
                    self.height.set_target(cfg.collapsed_height + 8.0);
                    self.corner_radius.set_target(16.0);
                } else {
                    self.width.set_target(cfg.peek_width);
                    self.height.set_target(cfg.peek_height);
                    self.corner_radius.set_target(24.0);
                }
                self.top_offset.set_target(top);
            }
            NotchState::Expanded => {
                let top = if cfg.style == NotchStyle::FloatingPill {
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
            NotchState::Hidden
        } else {
            NotchState::Collapsed
        };
        self.peek = None;
        self.hover_since = None;
        self.leave_since = None;
        self.last_interaction = Instant::now();
        self.apply_targets(cfg);
    }

    pub fn expand(&mut self, tab: ExpandedTab, cfg: &AppConfig) {
        if self.fullscreen_hidden || self.manual_hidden {
            return;
        }
        if self.state == NotchState::Expanded && self.active_tab != tab {
            // Crossfade the body when switching tabs.
            self.tab_fade.value = 0.0;
            self.tab_fade.velocity = 0.0;
            self.tab_fade.set_target(1.0);
        }
        if let Some(i) = self.tab_order.iter().position(|t| *t == tab) {
            self.tab_pos.set_target(i as f32);
        }
        self.state = NotchState::Expanded;
        self.active_tab = tab;
        self.peek = None;
        self.hover_since = None;
        self.leave_since = None;
        self.last_interaction = Instant::now();
        self.mascot_mood = MascotMood::Wave;
        self.apply_targets(cfg);
    }

    pub fn toggle_expand(&mut self, cfg: &AppConfig) {
        if self.state == NotchState::Expanded {
            self.pinned_open = false;
            self.collapse(cfg);
        } else if self.state != NotchState::Hidden {
            self.expand(self.active_tab, cfg);
        }
    }

    /// Shows a transient peek. A peek of the same kind that is already visible
    /// is updated in place (e.g. holding the volume key) instead of re-animating.
    pub fn show_peek(
        &mut self,
        kind: PeekKind,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        cfg: &AppConfig,
    ) {
        if self.fullscreen_hidden || self.manual_hidden || self.state == NotchState::Expanded {
            return;
        }
        if !cfg.power_alerts && matches!(kind, PeekKind::Charging { .. }) {
            return;
        }
        if !cfg.reminder_alerts && matches!(kind, PeekKind::Water | PeekKind::Task | PeekKind::Timer) {
            return;
        }
        if !cfg.key_alerts && matches!(kind, PeekKind::CapsLock(_) | PeekKind::Layout) {
            return;
        }
        if cfg.quiet_hours && !kind.essential() && FOCUS_ASSIST.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        if cfg.quiet_hours && !kind.essential() {
            let t = crate::util::local_now();
            let (qs, qe) = quiet_bounds(cfg.quiet_window);
            if in_quiet_window(t.wHour as u32 * 60 + t.wMinute as u32, qs, qe) {
                return;
            }
        }
        let duration_secs = match kind {
            PeekKind::Volume { .. } | PeekKind::Brightness(_) | PeekKind::CapsLock(_) => 1.6,
            PeekKind::Media => 3.0,
            PeekKind::Water | PeekKind::Task | PeekKind::Timer | PeekKind::LowBattery(_) => 4.0,
            PeekKind::Download => 3.5,
            PeekKind::Image => 3.0,
            PeekKind::Copied => 1.8,
            PeekKind::Notice => 3.5,
            _ => 2.5,
        };
        // The "Alerts stay" setting scales every banner (2.5 s = normal).
        let duration_secs = if matches!(kind, PeekKind::Volume { .. } | PeekKind::Brightness(_) | PeekKind::CapsLock(_)) {
            duration_secs
        } else {
            duration_secs * (cfg.peek_duration_ms as f32 / 2500.0).clamp(0.4, 2.0)
        };
        let now = Instant::now();
        if let (NotchState::Peek, Some(p)) = (self.state, self.peek.as_mut()) {
            if p.kind.same_slot(&kind) {
                p.kind = kind;
                p.title = title.into();
                p.subtitle = subtitle.into();
                p.started_at = now;
                p.duration_secs = duration_secs;
                self.last_interaction = now;
                return;
            }
        }
        self.state = NotchState::Peek;
        self.peek = Some(PeekBanner {
            kind,
            title: title.into(),
            subtitle: subtitle.into(),
            started_at: now,
            duration_secs,
        });
        self.last_interaction = now;
        self.apply_targets(cfg);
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
            NotchState::Hidden
        } else {
            NotchState::Collapsed
        };
        self.apply_targets(cfg);
    }

    pub fn set_fullscreen_hidden(&mut self, hidden: bool, cfg: &AppConfig) {
        if self.fullscreen_hidden == hidden {
            return;
        }
        self.fullscreen_hidden = hidden;
        self.state = if hidden || self.manual_hidden {
            NotchState::Hidden
        } else {
            NotchState::Collapsed
        };
        self.peek = None;
        self.apply_targets(cfg);
    }

    pub fn on_hover_change(&mut self, hovering: bool, cfg: &AppConfig) {
        self.hover_active = hovering;
        let now = Instant::now();
        if hovering {
            self.leave_since = None;
            self.collapse_deadline = None;
            if self.state == NotchState::Collapsed && self.hover_since.is_none() {
                self.hover_since = Some(now);
            }
            self.mascot_mood = MascotMood::Wave;
        } else {
            self.hover_since = None;
            if self.state == NotchState::Expanded
                && !self.input_focused
                && !self.pinned_open
                && self.leave_since.is_none()
            {
                self.leave_since = Some(now);
            }
            if self.state == NotchState::Collapsed {
                self.mascot_mood = MascotMood::Awake;
            }
        }
        self.apply_targets(cfg);
        self.last_interaction = now;
    }

    /// Collapses the expanded panel after `grace` unless the pointer arrives first.
    pub fn arm_auto_collapse(&mut self, grace: std::time::Duration) {
        if self.state != NotchState::Expanded || self.pinned_open || self.hover_active {
            return;
        }
        self.collapse_deadline = Some(Instant::now() + grace);
    }

    /// Restarts the hover-to-open timer: called while the pointer is still moving
    /// fast, so a quick pass across the top edge doesn't pop the panel open.
    pub fn restart_hover_dwell(&mut self) {
        if self.state == NotchState::Collapsed && self.hover_since.is_some() {
            self.hover_since = Some(Instant::now());
        }
    }

    pub fn update_cursor_look(&mut self, cursor_x: f32, notch_center_x: f32) {
        let diff = ((cursor_x - notch_center_x) / 90.0).clamp(-1.0, 1.0);
        self.look_x += (diff - self.look_x) * 0.35;
    }

    pub fn update_mascot_idle(&mut self, cfg: &AppConfig, has_live_activity: bool) {
        if !cfg.mascot_enabled || has_live_activity || self.state != NotchState::Collapsed {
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

        if self.state == NotchState::Peek {
            if self.hover_active {
                self.hold_peek();
            }
            if let Some(p) = &self.peek {
                if now.duration_since(p.started_at).as_secs_f32() >= p.duration_secs {
                    self.collapse(cfg);
                    changed = true;
                }
            }
        }

        if self.state == NotchState::Collapsed && self.hover_active && !cfg.open_click {
            if let Some(since) = self.hover_since {
                if now.duration_since(since).as_millis() as u64 >= cfg.hover_expand_delay_ms {
                    self.expand(self.active_tab, cfg);
                    changed = true;
                }
            }
        } else if self.state == NotchState::Expanded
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

        let fast = cfg.fast_animation;
        let mw = if self.width_glide { false } else { self.width.step(dt, fast) };
        let mh = self.height.step(dt, fast);
        let mt = self.top_offset.step(dt, fast);
        let mr = self.corner_radius.step(dt, fast);
        let mf = self.tab_fade.step(dt, true);
        let mp = self.tab_pos.step(dt, false);
        let anim = mw || mh || mt || mr || mf || mp;
        let pending = self.hover_since.is_some()
            || self.leave_since.is_some()
            || self.collapse_deadline.is_some()
            || self.state == NotchState::Peek;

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
        assert!(!s.step_motion(0.016, false, true));
        assert_eq!(s.value, 100.0);
        let mut m = SpringValue::new(0.0);
        m.set_target(100.0);
        assert!(m.step_motion(0.016, false, false));
        assert!(m.value < 100.0);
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
    fn quiet_presets() {
        assert_eq!(quiet_bounds(0), (1320, 420));
        assert_eq!(quiet_bounds(1), (1380, 480));
        assert_eq!(quiet_bounds(2), (0, 360));
        assert_eq!(quiet_bounds(9), (1320, 420));
    }
    #[test]
    fn essentials() {
        assert!(PeekKind::LowBattery(5).essential());
        assert!(!PeekKind::Water.essential());
    }
}
