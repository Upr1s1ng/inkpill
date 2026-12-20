//! Island rendering: collapsed live activities, peeks/HUDs and the expanded panel.

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;

use crate::config::{AppConfig, NotchStyle};
use crate::modules::audio::AppAudioSession;
use crate::modules::brightness::BrightnessState;
use crate::modules::clipboard::ClipEntry;
use crate::modules::command::{CmdKind, Command};
use crate::modules::devices::NetKind;
use crate::modules::discord::DiscordVoiceState;
use crate::modules::lyrics::{active_line_index, LyricsResult};
use crate::modules::media::MediaSnapshot;
use crate::modules::privacy::SensorUse;
use crate::modules::shelf::ShelfItem;
use crate::modules::shortcuts::AppShortcut;
use crate::modules::stopwatch::{format_centis, format_clock, Stopwatch};
use crate::modules::system_events::PowerInfo;
use crate::modules::tasks::{TaskFilter, TaskItem};
use crate::modules::timer::{live_timer, TimerState};
use crate::modules::water::WaterState;
use crate::os::d2d::D2dRenderer;
use crate::state::{ExpandedTab, FocusMode, MascotMood, NotchState, NotchStateMachine, PeekKind};
use crate::ui::icons::*;
use crate::ui::theme::*;
use crate::util::{fmt_duration, local_now, long_date};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
    fn cx(self) -> f32 {
        self.x + self.w * 0.5
    }
    fn cy(self) -> f32 {
        self.y + self.h * 0.5
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiAction {
    ToggleExpand,
    Collapse,
    TogglePin,
    SelectTab(ExpandedTab),
    SetStyle(NotchStyle),
    ToggleMascot,
    ToggleTabVisible(usize),
    ToggleHomeItem(usize),
    DiscordSetup,
    ToggleHomeDiscord,
    ToggleMuteIndicator,
    ToggleAutoUpdate,
    UpdateCheck,
    UpdateInstall,
    SpotifyConnect,
    SpotifyDisconnect,
    SpShuffle,
    SpRepeat,
    SpLike,
    /// Opens/closes the playlist drawer on the Music tab.
    SpLists,
    /// Index into `spotify::playlist_rows`.
    SpPlay(usize),
    SpPin(usize),
    /// Add the playing track to playlist row n.
    SpAdd(usize),
    /// Drawer view: false = playlists, true = up next.
    SpView(bool),
    /// Selects a page in the Settings window.
    SettingsPage(u8),
    SetPeekStay(u64),
    TogglePrivacy,
    ToggleHideFullscreen,
    ToggleAutostart,
    ToggleHud,
    ToggleDownloadAlerts,
    /// Opens / reveals the most recent finished download.
    OpenDownload,
    RevealDownload,
    /// Saves the clipboard image as a PNG and puts it on the shelf.
    SaveClipImage,
    SnoozeTask,
    FocusInput(u8), // 0 = search, 1 = task input, 2 = shortcut input
    SubmitSearch,
    DiscordMute,
    DiscordDeafen,
    DiscordLeave,
    /// Shifts the lyric timing by this many milliseconds.
    LyricSync(i32),
    LyricNext,
    /// Mutes / unmutes one person (index into the call's user list) for the user only.
    DiscordMuteUser(u32),
    DiscordUnlink,
    MediaTogglePlay,
    MediaNext,
    MediaPrev,
    MediaCycleSource,
    MediaToggleLyrics,
    ToggleSourceMute,
    SeekLyric(u32), // milliseconds
    ToggleMasterMute,
    ToggleAppMute(u32),
    SetTaskFilter(TaskFilter),
    AddTask,
    ToggleTask(u64),
    DeleteTask(u64),
    ClearCompletedTasks,
    TimerToggle,
    TimerReset,
    TimerPreset(u64, bool), // seconds, is_break
    TimerAdjust(i32),       // minutes
    SetFocusMode(FocusMode),
    /// Starts a one-shot countdown (seconds) on the Timer mode.
    QuickTimer(u64),
    StopwatchToggle,
    StopwatchLap,
    StopwatchReset,
    ToggleDeviceAlerts,
    ToggleQuietHours,
    TogglePowerAlerts,
    ToggleReminderAlerts,
    ToggleKeyAlerts,
    CopyDebugInfo,
    ReportProblem,
    OpenDataFolder,
    OpenLogs,
    ResetSettings,
    ExportSettings,
    ImportSettings,
    LaunchShortcut(usize),
    RemoveShortcut(u64),
    AddShortcut,
    OpenShelfItem(usize),
    RevealShelfItem(usize),
    RemoveShelfItem(usize),
    ClearShelf,
    CopyClip(usize),
    RemoveClip(usize),
    ClearClips,
    WaterAdd(u32),
    WaterUndo,
    WaterResetDay,
    WaterSnooze(u32),
    ToggleOpenClick,
    ToggleFastAnimation,
    SetStatusRing(u8),
    SetAccentTheme(u8),
    SetQuietWindow(u8),
    SetSpeakerMode(u8),
    SetSpeakerMax(u8),
    SetHotkeyMods(u8),
    SetUiSize(u8),
    SetLyricSize(u8),
    SetRoundness(u8),
    SetHPosition(u8),
    SetTheme(u8),
    SetLanguage(u8),
    SetRomanize(u8),
    ToggleChimes,
    SetWaterGoal(u32),
    /// Step a numeric setting up (+1) or down (-1) from the Settings window.
    Adjust(Knob, i8),
}

/// Numeric settings with a stepper row in the Settings window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Knob {
    HoverOpenDelay,
    HoverCloseDelay,
    TopMargin,
    MascotIdle,
    WaterGoal,
    BottleSize,
    FocusMins,
    BreakMins,
    LyricOffset,
}

/// Slider ids: 0 = seek, 1 = master volume, 2 = brightness, 3 = app volume (id = pid).
pub const SLIDER_SEEK: u8 = 0;
pub const SLIDER_VOLUME: u8 = 1;
pub const SLIDER_BRIGHTNESS: u8 = 2;
pub const SLIDER_APP: u8 = 3;
/// Volume of the app playing the current media (e.g. Spotify's own slider).
pub const SLIDER_SRC: u8 = 4;
/// Discord tab: a person's volume in the call (id = index into the user list), own mic, own speakers.
pub const SLIDER_DC_USER: u8 = 5;
pub const SLIDER_DC_IN: u8 = 6;
pub const SLIDER_DC_OUT: u8 = 7;

#[derive(Default)]
pub struct UiHitMap {
    pub buttons: Vec<(Rect, UiAction)>,
    /// Small controls drawn on top of larger click targets (checked before `buttons`).
    pub priority: Vec<(Rect, UiAction)>,
    pub sliders: Vec<(Rect, u8, u32)>,
    /// Pointer position in DIPs, if over the island.
    pub mouse: Option<(f32, f32)>,
    /// Header strip (wheel switches tabs here).
    pub header: Option<Rect>,
    /// Scrollable list region of the current tab.
    pub scroll_area: Option<Rect>,
    /// Number of rows hidden by the scroll limit (used to clamp scrolling).
    pub scroll_max: usize,
    /// Second scrollable list on tabs with two (Shelf: files beside clipboard).
    pub scroll_area2: Option<Rect>,
    pub scroll_max2: usize,
}

impl UiHitMap {
    pub fn clear(&mut self) {
        self.buttons.clear();
        self.priority.clear();
        self.sliders.clear();
        self.header = None;
        self.scroll_area = None;
        self.scroll_max = 0;
        self.scroll_area2 = None;
        self.scroll_max2 = 0;
    }

    pub fn push(&mut self, rect: Rect, action: UiAction) {
        self.buttons.push((rect, action));
    }

    pub fn push_slider(&mut self, rect: Rect, kind: u8, id: u32) {
        self.sliders.push((rect, kind, id));
    }

    pub fn push_priority(&mut self, rect: Rect, action: UiAction) {
        self.priority.push((rect, action));
    }

    pub fn hit_test(&self, px: f32, py: f32) -> Option<UiAction> {
        if let Some((_, a)) = self.priority.iter().rev().find(|(r, _)| r.contains(px, py)) {
            return Some(*a);
        }
        self.buttons
            .iter()
            .rev()
            .find(|(r, _)| r.contains(px, py))
            .map(|(_, a)| *a)
    }

    /// Slider under the point, with a little vertical slop so thin tracks are easy to grab.
    pub fn slider_at(&self, px: f32, py: f32) -> Option<(Rect, u8, u32)> {
        self.sliders
            .iter()
            .rev()
            .find(|(r, _, _)| {
                px >= r.x - 4.0 && px <= r.x + r.w + 4.0 && py >= r.y - 6.0 && py <= r.y + r.h + 6.0
            })
            .copied()
    }

    pub fn hovered(&self, r: Rect) -> bool {
        self.mouse.map(|(x, y)| r.contains(x, y)).unwrap_or(false)
    }

    /// True when the pointer is over anything clickable (for the hand cursor).
    pub fn over_interactive(&self) -> bool {
        match self.mouse {
            Some((x, y)) => {
                self.slider_at(x, y).is_some()
                    || self
                        .buttons
                        .iter()
                        .any(|(r, a)| r.contains(x, y) && *a != UiAction::ToggleExpand)
            }
            None => false,
        }
    }
}

pub struct ShellData<'a> {
    /// Monotonic seconds, drives ambient animation (EQ bars, pulses).
    pub anim_t: f32,
    pub media: &'a MediaSnapshot,
    pub art: Option<&'a ID2D1Bitmap>,
    /// Thumbnail of the last image copied to the clipboard.
    pub shot: Option<&'a ID2D1Bitmap>,
    pub lyrics: &'a LyricsResult,
    pub show_lyrics: bool,
    /// The Music tab's playlist drawer is open (Spotify only).
    pub show_lists: bool,
    /// Spotify is the playing source and its Web API link is up: show shuffle/repeat/like/playlists.
    pub sp_ctl: bool,
    /// Page shown in the Settings window.
    pub settings_page: u8,
    /// (volume, muted) of the app playing the media, if known.
    pub src_vol: Option<(f32, bool)>,
    /// Outgoing cover while the new one fades in (`art_swap` 0..1).
    pub prev_art: Option<&'a ID2D1Bitmap>,
    pub art_swap: f32,
    /// Outgoing title / artist while the new text slides in (`swap` 0..1, 1 = settled).
    pub prev_title: &'a str,
    pub prev_artist: &'a str,
    pub swap: f32,
    pub seek_preview: Option<f32>,
    pub master_vol: f32,
    pub master_muted: bool,
    pub brightness: BrightnessState,
    pub app_sessions: &'a [AppAudioSession],
    pub discord: &'a DiscordVoiceState,
    pub spotify: &'a crate::modules::spotify::SpotifyState,
    pub update: &'a crate::modules::updater::UpdateState,
    pub search_text: &'a str,
    pub task_input: &'a str,
    pub app_input: &'a str,
    pub focused_input: Option<u8>,
    pub task_filter: TaskFilter,
    pub tasks: &'a [&'a TaskItem],
    pub open_tasks: usize,
    pub done_tasks: usize,
    pub next_task: Option<&'a TaskItem>,
    pub timer: &'a TimerState,
    /// One-shot countdown (Focus tab, Timer mode) and the stopwatch.
    pub quick: &'a TimerState,
    pub stopwatch: &'a Stopwatch,
    pub focus_mode: FocusMode,
    /// What the Home search box currently means, if it is more than a web search.
    pub command: Option<&'a Command>,
    /// Album-art accent, already cross-faded between tracks.
    pub accent: D2D1_COLOR_F,
    pub shortcuts: &'a [AppShortcut],
    pub shelf: &'a [ShelfItem],
    pub clips: &'a [ClipEntry],
    pub water: &'a WaterState,
    pub power: Option<PowerInfo>,
    pub autostart: bool,
    pub scroll: usize,
    pub scroll2: usize,
    /// Files are being dragged over the island.
    pub drag_active: bool,
    /// Microphone / camera currently in use by some app.
    pub sensors: SensorUse,
    pub sys: crate::modules::sysstats::SysStats,
    pub sys_hist: &'a std::collections::VecDeque<(f32, f32)>,
    /// Busiest process (exe name, share of total CPU), while the Controls tab samples.
    pub top_proc: Option<(String, f32)>,
    /// Task id and 0..1 progress of the completion pop.
    pub task_pop: Option<(u64, f32)>,
}

impl ShellData<'_> {
    fn accent(&self) -> D2D1_COLOR_F {
        self.accent
    }

    /// Primary text with a hint of the album accent, for "what's playing now" highlights.
    fn accent_text(&self, amount: f32) -> D2D1_COLOR_F {
        mix(TEXT_PRIMARY, self.accent, amount)
    }
}

/// "40% · Export" -> Some(0.4); anything else -> None.
fn leading_percent(s: &str) -> Option<f32> {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() || !s[digits.len()..].starts_with('%') {
        return None;
    }
    digits
        .parse::<f32>()
        .ok()
        .map(|n| (n / 100.0).clamp(0.0, 1.0))
}

fn clock_hhmm() -> String {
    let t = local_now();
    format!("{:02}:{:02}", t.wHour, t.wMinute)
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Compact music tab (cover + transport), plus a lyrics drawer when toggled on.
const MUSIC_H: f32 = 204.0;
const LYRICS_DRAWER_H: f32 = 106.0;
const LISTS_DRAWER_H: f32 = 224.0;

/// How tall the expanded panel wants to be for a tab. Music hugs its content.
pub fn expanded_height_for(
    cfg: &AppConfig,
    tab: ExpandedTab,
    has_session: bool,
    lyrics_on: bool,
    lists_on: bool,
) -> f32 {
    match tab {
        ExpandedTab::Media if has_session => {
            MUSIC_H
                + if lists_on {
                    LISTS_DRAWER_H + 10.0
                } else if lyrics_on {
                    LYRICS_DRAWER_H + 10.0
                } else {
                    0.0
                }
        }
        ExpandedTab::Media => 220.0,
        ExpandedTab::Settings => cfg.expanded_height + 214.0,
        ExpandedTab::Discord => cfg.expanded_height + 64.0,
        ExpandedTab::Today => 116.0 + home_body_h(cfg),
        _ => cfg.expanded_height,
    }
}

/// Height of the Home card area (below search row) that fits exactly what is switched on.
fn home_body_h(cfg: &AppConfig) -> f32 {
    let show = |i: usize| cfg.home_hidden & (1 << i) == 0;
    let tab_on = |t: ExpandedTab| ExpandedTab::visible(cfg.hidden_tabs).contains(&t);
    let rings = (show(2) && tab_on(ExpandedTab::Tasks))
        || (show(3) && tab_on(ExpandedTab::Water))
        || (show(4) && tab_on(ExpandedTab::Timer));
    let mut parts: Vec<f32> = Vec::new();
    if show(1) {
        parts.push(86.0);
    }
    if rings {
        parts.push(58.0);
    }
    if show(5) {
        parts.push(60.0);
    }
    let mut right: f32 = parts.iter().sum::<f32>() + 8.0 * (parts.len().max(1) as f32 - 1.0);
    if cfg.home_discord {
        right += if parts.is_empty() { 44.0 } else { 52.0 };
    }
    let left: f32 = if show(6) { 204.0 } else { 0.0 };
    left.max(right).max(60.0)
}

/// Text that swaps with the previous string: old slides up and fades, new rises in.
fn draw_swap_text(
    d2d: &D2dRenderer,
    data: &ShellData<'_>,
    cur: &str,
    prev: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: D2D1_COLOR_F,
    fmt: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    align: u8,
) {
    if data.swap >= 1.0 || prev.is_empty() {
        d2d.draw_text(cur, x, y, w, h, color, fmt, align);
        return;
    }
    let e = ease_out(data.swap);
    let travel = h * 0.6;
    d2d.push_clip(x - 2.0, y, w + 4.0, h);
    d2d.draw_text(
        prev,
        x,
        y - travel * e,
        w,
        h,
        with_alpha(color, color.a * (1.0 - e)),
        fmt,
        align,
    );
    d2d.draw_text(
        cur,
        x,
        y + travel * (1.0 - e),
        w,
        h,
        with_alpha(color, color.a * e),
        fmt,
        align,
    );
    d2d.pop_clip();
}

// ============================================================================
// Widgets
// ============================================================================

/// Lighter version of a colour (towards white).
fn lighten(c: D2D1_COLOR_F, amt: f32) -> D2D1_COLOR_F {
    mix(c, rgba(255, 255, 255, c.a), amt)
}

/// Darker version of a colour (towards black).
fn darken(c: D2D1_COLOR_F, amt: f32) -> D2D1_COLOR_F {
    mix(c, rgba(0, 0, 0, c.a), amt)
}

/// Frosted-glass surface: lit from above, with a hairline edge that fades out downward.
fn glass(d2d: &D2dRenderer, r: Rect, rad: f32, strength: f32) {
    d2d.fill_round_rect_v(
        r.x,
        r.y,
        r.w,
        r.h,
        rad,
        rgba(255, 255, 255, 0.075 * strength),
        rgba(255, 255, 255, 0.028 * strength),
    );
    d2d.draw_round_rect_v(
        r.x,
        r.y,
        r.w,
        r.h,
        rad,
        rgba(255, 255, 255, 0.15 * strength),
        rgba(255, 255, 255, 0.025 * strength),
        1.0,
    );
}

fn card(d2d: &D2dRenderer, r: Rect) {
    glass(d2d, r, 20.0, 1.0);
}

/// A card washed with a colour from its top-left corner.
fn card_tinted(d2d: &D2dRenderer, r: Rect, tint: D2D1_COLOR_F, amount: f32) {
    card(d2d, r);
    // Rounded wash (a clipped glow leaked square corners past the card's radius).
    let rad = 20.0_f32.min(r.h * 0.5);
    d2d.fill_round_rect_diag(
        r.x + 1.0,
        r.y + 1.0,
        r.w - 2.0,
        r.h - 2.0,
        rad,
        with_alpha(tint, amount * 0.9),
        with_alpha(tint, 0.0),
    );
}

#[derive(Clone, Copy)]
enum Btn {
    Primary,
    Secondary,
    Tinted(D2D1_COLOR_F),
}

fn button(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    r: Rect,
    label: &str,
    kind: Btn,
    action: UiAction,
) {
    let hov = hits.hovered(r);
    let rad = r.h * 0.5;
    match kind {
        Btn::Primary => {
            let (a, b) = if hov {
                (rgba(255, 255, 255, 1.0), rgba(236, 240, 255, 1.0))
            } else {
                (rgba(255, 255, 255, 0.98), rgba(222, 228, 248, 0.96))
            };
            d2d.fill_round_rect_v(r.x, r.y, r.w, r.h, rad, a, b);
            d2d.draw_text(
                label,
                r.x,
                r.y,
                r.w,
                r.h,
                ICON_ON_WHITE,
                &d2d.font_semibold,
                1,
            );
        }
        Btn::Secondary => {
            glass(d2d, r, rad, if hov { 1.9 } else { 1.2 });
            d2d.draw_text(label, r.x, r.y, r.w, r.h, TEXT_PRIMARY, &d2d.font_small, 1);
        }
        Btn::Tinted(c) => {
            d2d.fill_round_rect_v(
                r.x,
                r.y,
                r.w,
                r.h,
                rad,
                with_alpha(c, if hov { 0.34 } else { 0.24 }),
                with_alpha(c, if hov { 0.20 } else { 0.12 }),
            );
            d2d.draw_round_rect_v(
                r.x,
                r.y,
                r.w,
                r.h,
                rad,
                with_alpha(c, 0.55),
                with_alpha(c, 0.12),
                1.0,
            );
            d2d.draw_text(
                label,
                r.x,
                r.y,
                r.w,
                r.h,
                lighten(c, 0.25),
                &d2d.font_semibold,
                1,
            );
        }
    }
    hits.push(r, action);
}

/// Circular icon button; `draw` paints the glyph at the center in the given color.
fn icon_button(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    cx: f32,
    cy: f32,
    rad: f32,
    active: bool,
    action: UiAction,
    draw: impl Fn(&D2dRenderer, f32, f32, D2D1_COLOR_F),
) {
    let r = Rect::new(cx - rad, cy - rad, rad * 2.0, rad * 2.0);
    let hov = hits.hovered(r);
    glass(
        d2d,
        r,
        rad,
        if active {
            2.6
        } else if hov {
            2.0
        } else {
            1.1
        },
    );
    draw(
        d2d,
        cx,
        cy,
        if active || hov {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        },
    );
    hits.push(r, action);
}

fn segmented(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    r: Rect,
    labels: &[&str],
    active: usize,
    action: impl Fn(usize) -> UiAction,
) {
    glass(d2d, r, r.h * 0.5, 0.8);
    let n = labels.len().max(1) as f32;
    let seg_w = (r.w - 6.0) / n;
    for (i, lbl) in labels.iter().enumerate() {
        let sr = Rect::new(r.x + 3.0 + i as f32 * seg_w, r.y + 3.0, seg_w, r.h - 6.0);
        let is_active = i == active;
        if is_active {
            d2d.fill_round_rect_v(
                sr.x,
                sr.y,
                sr.w,
                sr.h,
                sr.h * 0.5,
                rgba(255, 255, 255, 0.26),
                rgba(255, 255, 255, 0.13),
            );
            d2d.draw_round_rect_v(
                sr.x,
                sr.y,
                sr.w,
                sr.h,
                sr.h * 0.5,
                rgba(255, 255, 255, 0.30),
                rgba(255, 255, 255, 0.05),
                1.0,
            );
        } else if hits.hovered(sr) {
            d2d.fill_round_rect(
                sr.x,
                sr.y,
                sr.w,
                sr.h,
                sr.h * 0.5,
                rgba(255, 255, 255, 0.07),
            );
        }
        d2d.draw_text(
            lbl,
            sr.x,
            sr.y,
            sr.w,
            sr.h,
            if is_active {
                TEXT_PRIMARY
            } else {
                TEXT_SECONDARY
            },
            if is_active {
                &d2d.font_semibold
            } else {
                &d2d.font_small
            },
            1,
        );
        hits.push(sr, action(i));
    }
}

fn slider_thin(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    r: Rect,
    val: f32,
    fill: D2D1_COLOR_F,
    kind: u8,
    id: u32,
) {
    let v = val.clamp(0.0, 1.0);
    let hov = hits
        .mouse
        .map(|(x, y)| {
            x >= r.x - 4.0 && x <= r.x + r.w + 4.0 && y >= r.y - 6.0 && y <= r.y + r.h + 6.0
        })
        .unwrap_or(false);
    let th = if hov { 6.0 } else { 4.0 };
    let cy = r.cy();
    d2d.fill_round_rect(
        r.x,
        cy - th * 0.5,
        r.w,
        th,
        th * 0.5,
        rgba(255, 255, 255, 0.12),
    );
    let fw = (r.w * v).max(th);
    d2d.fill_round_rect_diag(
        r.x,
        cy - th * 0.5,
        fw,
        th,
        th * 0.5,
        fill,
        lighten(fill, 0.35),
    );
    let hx = r.x + fw.max(r.w * v);
    // Luminous head: soft halo always, solid knob while hovered.
    d2d.fill_glow(
        hx,
        cy,
        11.0,
        11.0,
        with_alpha(fill, if hov { 0.55 } else { 0.35 }),
    );
    d2d.fill_circle(hx, cy, if hov { 6.0 } else { 3.6 }, PILL_WHITE);
    hits.push_slider(r, kind, id);
}

/// Control-Center style thick slider: glass track, glowing gradient fill, a lit top edge.
fn slider_thick(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    r: Rect,
    val: f32,
    fill: D2D1_COLOR_F,
    kind: u8,
    id: u32,
) {
    let v = val.clamp(0.0, 1.0);
    let rad = r.h * 0.5;
    glass(d2d, r, rad, 0.9);
    let fw = (r.w * v).max(r.h);
    let hov = hits.hovered(r);
    // Inset pill so the fill never touches the glass rim; fully rounded at both ends.
    let inset = 2.0;
    let fr = Rect::new(
        r.x + inset,
        r.y + inset,
        (fw - inset * 2.0).max(r.h - inset * 2.0),
        r.h - inset * 2.0,
    );
    let a = if hov { 1.0 } else { 0.94 };
    d2d.fill_round_rect_diag(
        fr.x,
        fr.y,
        fr.w,
        fr.h,
        fr.h * 0.5,
        with_alpha(darken(fill, 0.12), a),
        with_alpha(lighten(fill, 0.22), a),
    );
    // Top sheen, kept inside the pill.
    d2d.fill_round_rect_v(
        fr.x + 2.0,
        fr.y + 1.0,
        fr.w - 4.0,
        fr.h * 0.45,
        fr.h * 0.22,
        rgba(255, 255, 255, 0.28),
        rgba(255, 255, 255, 0.0),
    );
    // Thin grip line at the leading edge.
    if fr.w > r.h {
        d2d.fill_round_rect(
            fr.x + fr.w - 9.0,
            r.cy() - 8.0,
            2.5,
            16.0,
            1.25,
            rgba(0, 0, 0, 0.16),
        );
    }
    hits.push_slider(r, kind, id);
}

fn text_input(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    r: Rect,
    value: &str,
    placeholder: &str,
    focused: bool,
    id: u8,
    left_pad: f32,
) {
    let hov = hits.hovered(r);
    glass(
        d2d,
        r,
        r.h * 0.5,
        if focused {
            2.0
        } else if hov {
            1.5
        } else {
            1.0
        },
    );
    if focused {
        d2d.draw_round_rect(r.x, r.y, r.w, r.h, r.h * 0.5, with_alpha(SKY, 0.85), 1.4);
        d2d.fill_glow(
            r.x + r.w * 0.5,
            r.y + r.h,
            r.w * 0.5,
            r.h * 1.4,
            with_alpha(SKY, 0.10),
        );
    }
    let tx = r.x + left_pad;
    let tw = r.w - left_pad - 14.0;
    if value.is_empty() {
        d2d.draw_text(
            placeholder,
            tx,
            r.y,
            tw,
            r.h,
            TEXT_MUTED,
            &d2d.font_small,
            0,
        );
        if focused {
            d2d.fill_rect(tx, r.cy() - 7.0, 1.5, 14.0, SKY);
        }
    } else {
        let width = d2d.measure_text(value, &d2d.font_small);
        // Keep the tail (and caret) visible when the text overflows.
        let align = if width > tw { 2 } else { 0 };
        d2d.push_clip(tx, r.y, tw + 2.0, r.h);
        d2d.draw_text(
            value,
            if align == 2 { tx - 4000.0 } else { tx },
            r.y,
            if align == 2 { tw + 4000.0 } else { tw + 200.0 },
            r.h,
            TEXT_PRIMARY,
            &d2d.font_small,
            align,
        );
        d2d.pop_clip();
        if focused {
            let cx = tx + width.min(tw) + 1.0;
            d2d.fill_rect(cx, r.cy() - 7.0, 1.5, 14.0, SKY);
        }
    }
    hits.push(r, UiAction::FocusInput(id));
}

/// Rounded-square icon badge with a coloured glow, used by peeks.
fn badge(d2d: &D2dRenderer, r: Rect, col: D2D1_COLOR_F) {
    d2d.fill_glow(
        r.cx(),
        r.cy() + 3.0,
        r.w * 0.95,
        r.h * 0.85,
        with_alpha(col, 0.28),
    );
    d2d.fill_round_rect_v(
        r.x,
        r.y,
        r.w,
        r.h,
        14.0,
        with_alpha(col, 0.40),
        with_alpha(col, 0.15),
    );
    d2d.draw_round_rect_v(
        r.x,
        r.y,
        r.w,
        r.h,
        14.0,
        with_alpha(col, 0.65),
        with_alpha(col, 0.10),
        1.0,
    );
}

/// Spectrum-style bars: rounded, gradient, with a soft glow underneath.
fn draw_spectrum(
    d2d: &D2dRenderer,
    x: f32,
    cy: f32,
    n: usize,
    bw: f32,
    gap: f32,
    max_h: f32,
    t: f32,
    playing: bool,
    col: D2D1_COLOR_F,
) {
    for i in 0..n {
        let fi = i as f32;
        let h = if playing {
            let a = (t * 6.1 + fi * 1.9).sin() * 0.5 + 0.5;
            let b = (t * 3.7 + fi * 2.3).sin() * 0.5 + 0.5;
            let c = (t * 9.3 + fi * 0.7).sin() * 0.5 + 0.5;
            (0.2 + 0.8 * (a * 0.45 + b * 0.35 + c * 0.2)) * max_h
        } else {
            max_h * 0.16
        };
        let bx = x + fi * (bw + gap);
        d2d.fill_round_rect_v(bx, cy - h * 0.5, bw, h, bw * 0.5, lighten(col, 0.35), col);
    }
}

fn draw_art(d2d: &D2dRenderer, data: &ShellData<'_>, r: Rect, rad: f32) {
    if let Some(bmp) = data.art {
        match (data.prev_art, data.art_swap < 1.0) {
            (Some(prev), true) => {
                d2d.draw_bitmap_rounded(prev, r.x, r.y, r.w, r.h, rad, 1.0);
                d2d.draw_bitmap_rounded(bmp, r.x, r.y, r.w, r.h, rad, ease(data.art_swap));
            }
            _ => d2d.draw_bitmap_rounded(bmp, r.x, r.y, r.w, r.h, rad, 1.0),
        }
    } else {
        let acc = data.accent();
        if let Ok(g) = d2d.linear_gradient_xy(
            (r.x, r.y),
            (r.x + r.w, r.y + r.h),
            with_alpha(acc, 0.55),
            with_alpha(VIOLET, 0.35),
        ) {
            let rr = windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                    left: r.x,
                    top: r.y,
                    right: r.x + r.w,
                    bottom: r.y + r.h,
                },
                radiusX: rad,
                radiusY: rad,
            };
            unsafe { d2d.target.FillRoundedRectangle(&rr, &g) };
        }
        draw_icon_music(
            d2d,
            r.cx(),
            r.cy(),
            r.w.min(r.h) * 0.22,
            rgba(255, 255, 255, 0.85),
        );
    }
}

fn draw_battery_glyph(d2d: &D2dRenderer, x: f32, cy: f32, w: f32, pct: u8, charging: bool) {
    let h = w * 0.48;
    let col = if charging {
        EMERALD
    } else if pct <= 20 {
        ROSE
    } else {
        TEXT_PRIMARY
    };
    d2d.draw_round_rect(
        x,
        cy - h * 0.5,
        w,
        h,
        h * 0.3,
        with_alpha(TEXT_PRIMARY, 0.45),
        1.2,
    );
    d2d.fill_round_rect(
        x + w + 0.8,
        cy - h * 0.18,
        1.8,
        h * 0.36,
        0.8,
        with_alpha(TEXT_PRIMARY, 0.45),
    );
    let inner = (w - 4.0) * (pct as f32 / 100.0).clamp(0.04, 1.0);
    d2d.fill_round_rect(
        x + 2.0,
        cy - h * 0.5 + 2.0,
        inner,
        h - 4.0,
        (h - 4.0) * 0.3,
        col,
    );
    if charging {
        // Tiny bolt
        let bx = x + w * 0.5;
        d2d.fill_triangle(
            (bx + 1.2, cy - h * 0.42),
            (bx - 2.6, cy + 0.6),
            (bx + 0.2, cy + 0.6),
            ICON_ON_WHITE,
        );
        d2d.fill_triangle(
            (bx - 1.2, cy + h * 0.42),
            (bx + 2.6, cy - 0.6),
            (bx - 0.2, cy - 0.6),
            ICON_ON_WHITE,
        );
    }
}

fn draw_icon_caps(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.fill_triangle(
        (cx, cy - r),
        (cx - r * 0.85, cy + r * 0.05),
        (cx + r * 0.85, cy + r * 0.05),
        col,
    );
    d2d.fill_rect(cx - r * 0.38, cy, r * 0.76, r * 0.45, col);
    d2d.fill_rect(cx - r * 0.38, cy + r * 0.62, r * 0.76, r * 0.3, col);
}

fn draw_icon_keyboard(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.draw_round_rect(cx - r, cy - r * 0.62, r * 2.0, r * 1.24, r * 0.25, col, 1.4);
    for row in 0..2 {
        for k in 0..4 {
            d2d.fill_rect(
                cx - r * 0.7 + k as f32 * r * 0.42,
                cy - r * 0.32 + row as f32 * r * 0.36,
                r * 0.22,
                r * 0.2,
                col,
            );
        }
    }
    d2d.fill_rect(cx - r * 0.45, cy + r * 0.38, r * 0.9, r * 0.14, col);
}

fn draw_icon_x(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.draw_line(cx - r, cy - r, cx + r, cy + r, col, 1.5);
    d2d.draw_line(cx + r, cy - r, cx - r, cy + r, col, 1.5);
}

// ============================================================================
// Shell
// ============================================================================

/// Colour a tab bathes the panel in (the music tab uses the album accent).
fn tab_tint(tab: ExpandedTab, data: &ShellData<'_>) -> D2D1_COLOR_F {
    match tab {
        ExpandedTab::Today => rgba(132, 118, 255, 1.0),
        ExpandedTab::Media => data.accent(),
        ExpandedTab::Tasks => EMERALD,
        ExpandedTab::Timer => SKY,
        ExpandedTab::Water => WATER_CYAN,
        ExpandedTab::Shelf => rgba(255, 168, 92, 1.0),
        ExpandedTab::HUD => rgba(255, 112, 172, 1.0),
        ExpandedTab::Discord => DISCORD_BLURPLE,
        ExpandedTab::Settings => rgba(120, 146, 200, 1.0),
    }
}

/// Tint at the (fractional) position of the header highlight, so colour glides between tabs.
fn panel_tint(sm: &NotchStateMachine, data: &ShellData<'_>) -> D2D1_COLOR_F {
    if sm.active_tab == ExpandedTab::Settings {
        return tab_tint(ExpandedTab::Settings, data);
    }
    let n = sm.tab_order.len();
    let p = sm.tab_pos.value.clamp(0.0, (n - 1) as f32);
    let a = p.floor() as usize;
    let b = (a + 1).min(n - 1);
    mix(
        tab_tint(sm.tab_order[a], data),
        tab_tint(sm.tab_order[b], data),
        p - a as f32,
    )
}

pub fn draw_shell(
    d2d: &D2dRenderer,
    sm: &NotchStateMachine,
    cfg: &AppConfig,
    data: &ShellData<'_>,
    canvas_w: f32,
    hits: &mut UiHitMap,
) {
    hits.clear();
    if sm.state == NotchState::Hidden {
        return;
    }

    let w = sm.width.value;
    let h = sm.height.value;
    let x = (canvas_w - w) * 0.5;
    let y = sm.top_offset.value;
    let r = sm.corner_radius.value * crate::state::radius_scale();

    // Minimal style collapses to a thin bezel bar with a status dot.
    if cfg.style == NotchStyle::Minimal
        && sm.state == NotchState::Collapsed
        && h < cfg.collapsed_height
    {
        d2d.draw_top_edge_notch(
            x,
            y,
            w,
            h,
            5.0,
            5.0,
            BG_MINIMAL,
            BG_MINIMAL,
            rgba(0, 0, 0, 0.0),
        );
        let dot = if live_timer(data.timer, data.quick).is_some() {
            SKY
        } else if data.stopwatch.running {
            AMBER
        } else if data.media.is_playing {
            data.accent()
        } else if data.discord.in_voice() {
            EMERALD
        } else {
            rgba(255, 255, 255, 0.0)
        };
        if dot.a > 0.0 {
            d2d.fill_circle(x + w * 0.5, y + h * 0.5, 2.0, dot);
        }
        hits.push(
            Rect::new(x - 6.0, y, w + 12.0, h + 6.0),
            UiAction::ToggleExpand,
        );
        return;
    }

    let ch = cfg.collapsed_height;
    let exp_p = ease((h - ch) / (sm.expanded_h - ch).max(1.0));
    let tint = panel_tint(sm, data);
    // Live music: the island's edge picks up the cover colour.
    let live_music = data.media.has_track() && data.media.is_playing;
    let edge = if exp_p > 0.02 {
        mix(rgba(255, 255, 255, 0.06), with_alpha(tint, 0.34), exp_p)
    } else if live_music {
        with_alpha(data.accent(), 0.30)
    } else {
        rgba(255, 255, 255, 0.07)
    };
    match cfg.style {
        NotchStyle::FloatingPill => {
            if let Ok(grad) = d2d.linear_gradient(y, y + h, BG_TOP, BG_BOTTOM) {
                let rr = windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                    rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h,
                    },
                    radiusX: r.min(h * 0.5),
                    radiusY: r.min(h * 0.5),
                };
                unsafe { d2d.target.FillRoundedRectangle(&rr, &grad) };
            }
            d2d.draw_round_rect(x, y, w, h, r.min(h * 0.5), edge, 1.0);
            if exp_p > 0.02 {
                let rad = r.min(h * 0.5);
                d2d.glow_in_round_rect(
                    (x, y, w, h, rad),
                    (x + w * 0.14, y + h * 1.02, w * 0.62, h),
                    with_alpha(tint, 0.30 * exp_p),
                );
                d2d.glow_in_round_rect(
                    (x, y, w, h, rad),
                    (x + w * 0.94, y, w * 0.46, h * 0.75),
                    with_alpha(mix(tint, VIOLET, 0.65), 0.15 * exp_p),
                );
            }
        }
        _ => {
            let ear = (r * 0.45).clamp(8.0, 14.0);
            d2d.draw_top_edge_notch(x, y, w, h, r, ear, BG_TOP, BG_BOTTOM, edge);
            let outline = (x, y, w, h, r, ear);
            if exp_p > 0.02 {
                // Aurora: tab-tinted light pooling bottom-left, a violet wash top-right.
                d2d.glow_in_notch(
                    outline,
                    (x + w * 0.14, y + h * 1.02, w * 0.62, h * 1.0),
                    with_alpha(tint, 0.30 * exp_p),
                );
                d2d.glow_in_notch(
                    outline,
                    (x + w * 0.94, y + h * 0.0, w * 0.46, h * 0.75),
                    with_alpha(mix(tint, VIOLET, 0.65), 0.15 * exp_p),
                );
            } else if live_music {
                d2d.glow_in_notch(
                    outline,
                    (x + 26.0, y + h * 0.5, w * 0.55, h * 1.6),
                    with_alpha(data.accent(), 0.22),
                );
            }
        }
    }

    d2d.push_clip(x, y, w, h);
    match sm.state {
        NotchState::Peek => {
            let target_h = if sm.peek.as_ref().map(|p| p.kind.is_hud()).unwrap_or(false) {
                ch + 8.0
            } else {
                cfg.peek_height
            };
            let op = ease((h - ch + 2.0) / (target_h - ch + 2.0).max(1.0));
            let layered = d2d.push_opacity(op);
            draw_peek(d2d, sm, data, x, y, w, h, hits);
            if layered {
                d2d.pop_layer();
            }
        }
        _ => {
            let p = ((h - ch) / (sm.expanded_h - ch).max(1.0)).clamp(0.0, 1.0);
            if p < 0.45 {
                let q = p / 0.45;
                let layered = d2d.push_opacity(1.0 - q * q);
                // Privacy dots take a slot at the right end, iOS-style.
                let dots = data.sensors.mic as u8 + data.sensors.camera as u8;
                let dot_w = if dots > 0 {
                    6.0 + 9.0 * dots as f32
                } else {
                    0.0
                };
                // A two-row lyric makes the island 16 DIP taller; the content box must follow it
                // or the text sits against the top edge.
                let cap = ch + if sm.live_tall { 20.0 } else { 4.0 };
                draw_collapsed(d2d, sm, cfg, data, x, y, w - dot_w, h.min(cap), hits);
                if dots > 0 {
                    let cy = y + h.min(cap) * 0.5;
                    let mut dx = x + w - 14.0;
                    if data.sensors.camera {
                        d2d.fill_circle(dx, cy, 3.4, EMERALD);
                        dx -= 9.0;
                    }
                    if data.sensors.mic {
                        d2d.fill_circle(dx, cy, 3.4, rgba(255, 159, 10, 1.0));
                    }
                }
                if layered {
                    d2d.pop_layer();
                }
            }
            if p > 0.4 {
                let op = ease((p - 0.4) / 0.6) * ease(sm.tab_fade.value);
                let layered = d2d.push_opacity(op);
                // Lay out against the final geometry, then scale it with the island from
                // its top centre so content grows with the shape instead of being sliced.
                let ex = (canvas_w - cfg.expanded_width) * 0.5;
                let ey = sm.top_offset.target;
                // Tab switches also ease in from a slightly smaller scale, so content settles into place.
                let tab_sc = 0.975 + 0.025 * ease(sm.tab_fade.value.clamp(0.0, 1.0));
                let sc = (w / cfg.expanded_width).clamp(0.6, 1.0) * tab_sc;
                let scaled = sc < 0.999;
                if scaled {
                    d2d.set_scale_around(sc, canvas_w * 0.5, y);
                }
                draw_expanded(
                    d2d,
                    sm,
                    cfg,
                    data,
                    ex,
                    ey,
                    cfg.expanded_width,
                    sm.expanded_h,
                    hits,
                );
                if scaled {
                    d2d.set_offset(0.0, 0.0);
                }
                if layered {
                    d2d.pop_layer();
                }
            }
        }
    }
    d2d.pop_clip();

    // Muted / deafened badge just left of the island (not while the panel is open).
    if voice_badge_visible(cfg, data.discord)
        && sm.state != NotchState::Expanded
        && sm.state != NotchState::Hidden
    {
        let (bx, by) = (x - 21.0, y + cfg.collapsed_height * 0.5);
        d2d.fill_circle(bx, by, 13.0, rgba(14, 16, 26, 0.96));
        d2d.draw_circle(bx, by, 13.0, with_alpha(ROSE, 0.55), 1.2);
        if data.discord.deafened {
            draw_icon_headphones(d2d, bx, by, 6.6, ROSE, true);
        } else {
            draw_icon_mic(d2d, bx, by, 6.6, ROSE, true);
        }
    }

    // Who is talking in the call, right of the island.
    if sm.state != NotchState::Expanded && sm.state != NotchState::Hidden {
        draw_speakers(d2d, cfg, data.discord, x + w, y + cfg.collapsed_height * 0.5);
    }
}

/// Whether the muted / deafened badge is showing (the window also widens its clickable area).
pub fn voice_badge_visible(cfg: &AppConfig, dc: &DiscordVoiceState) -> bool {
    cfg.mute_indicator
        && dc.rpc == crate::modules::discord::RpcStatus::Ready
        && dc.channel.is_some()
        && (dc.muted || dc.deafened)
}

/// Width of one avatar slot right of the island, in DIPs.
pub const SPEAKER_SLOT: f32 = 28.0;

/// Who to show beside the island: (avatars, how many more are folded into a "+N" chip).
/// Talkers come first so the cap never hides someone who is speaking.
pub fn speaker_list<'a>(
    cfg: &AppConfig,
    dc: &'a DiscordVoiceState,
) -> (Vec<(&'a crate::modules::discord::VoiceUser, f32)>, usize) {
    if cfg.speaker_mode == 0 || dc.rpc != crate::modules::discord::RpcStatus::Ready || dc.channel.is_none() {
        return (Vec::new(), 0);
    }
    let mut v: Vec<_> = dc
        .users
        .iter()
        .filter(|u| !u.is_me)
        .filter_map(|u| speaker_alpha(cfg.speaker_mode, u).map(|a| (u, a)))
        .collect();
    v.sort_by_key(|(u, _)| !u.speaking); // stable: talkers first
    let cap = cfg.speaker_max.clamp(1, 6) as usize;
    if v.len() <= cap {
        return (v, 0);
    }
    // Over the cap: the last slot becomes the "+N" chip.
    let keep = cap - 1;
    let extra = v.len() - keep;
    v.truncate(keep);
    (v, extra)
}

const SPEAKER_HOLD: f32 = 1.4;
const SPEAKER_FADE: f32 = 0.35;

thread_local! {
    static LAST_SPOKE: std::cell::RefCell<std::collections::HashMap<String, std::time::Instant>> = Default::default();
}

/// Opacity of a user's avatar: 1 while talking, then it lingers `SPEAKER_HOLD` s and fades out
/// (mode 1); mode 2 keeps everyone (dimmed by the caller when quiet).
fn speaker_alpha(mode: u8, u: &crate::modules::discord::VoiceUser) -> Option<f32> {
    if mode == 2 {
        return Some(1.0);
    }
    LAST_SPOKE.with(|m| {
        let mut m = m.borrow_mut();
        if u.speaking {
            m.insert(u.id.clone(), std::time::Instant::now());
            return Some(1.0);
        }
        let t = m.get(&u.id)?.elapsed().as_secs_f32();
        if t >= SPEAKER_HOLD {
            m.remove(&u.id);
            None
        } else {
            Some(((SPEAKER_HOLD - t) / SPEAKER_FADE).min(1.0))
        }
    })
}

/// True while someone is lingering / fading out, so the window keeps repainting.
pub fn speaker_fading(cfg: &AppConfig, dc: &DiscordVoiceState) -> bool {
    cfg.speaker_mode == 1 && speaker_list(cfg, dc).0.iter().any(|(u, _)| !u.speaking)
}

/// Slots (avatars + overflow chip) the speaker strip needs; widens the window region.
pub fn speaker_slots(cfg: &AppConfig, dc: &DiscordVoiceState) -> usize {
    let (v, extra) = speaker_list(cfg, dc);
    v.len() + usize::from(extra > 0)
}

/// Discord-overlay style strip of voice-call participants right of the island.
fn draw_speakers(d2d: &D2dRenderer, cfg: &AppConfig, dc: &DiscordVoiceState, x_right: f32, cy: f32) {
    let (users, extra) = speaker_list(cfg, dc);
    let mut cx = x_right + 6.0 + SPEAKER_SLOT * 0.5;
    for (u, alpha) in users {
        let r = 11.0;
        let layered = alpha < 1.0 && d2d.push_opacity(alpha);
        if u.speaking {
            d2d.fill_glow(cx, cy, r + 5.0, r + 5.0, with_alpha(EMERALD, 0.30));
        }
        d2d.fill_circle(cx, cy, r, rgba(14, 16, 26, 0.96));
        if let Some(b) = avatar_bitmap(d2d, u) {
            d2d.draw_bitmap_rounded(&b, cx - r, cy - r, r * 2.0, r * 2.0, r, if u.speaking || cfg.speaker_mode == 1 { 1.0 } else { 0.7 });
        } else {
            let initial: String = u.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
            d2d.draw_text(&initial, cx - r, cy - r, r * 2.0, r * 2.0, TEXT_SECONDARY, &d2d.font_semibold, 1);
        }
        if u.speaking {
            d2d.draw_circle(cx, cy, r + 1.5, EMERALD, 2.0);
        } else {
            d2d.draw_circle(cx, cy, r + 0.5, rgba(255, 255, 255, 0.14), 1.0);
        }
        if layered {
            d2d.pop_layer();
        }
        cx += SPEAKER_SLOT;
    }
    if extra > 0 {
        let r = 11.0;
        d2d.fill_circle(cx, cy, r, rgba(30, 34, 50, 0.97));
        d2d.draw_circle(cx, cy, r + 0.5, rgba(255, 255, 255, 0.18), 1.0);
        d2d.draw_text(&format!("+{extra}"), cx - r, cy - r, r * 2.0, r * 2.0, TEXT_PRIMARY, &d2d.font_small, 1);
    }
}

// ============================================================================
// Collapsed island + live activities
// ============================================================================

fn draw_collapsed(
    d2d: &D2dRenderer,
    sm: &NotchStateMachine,
    cfg: &AppConfig,
    data: &ShellData<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    hits: &mut UiHitMap,
) {
    let cy = y + h * 0.5;
    hits.push(Rect::new(x, y, w, h), UiAction::ToggleExpand);

    // Live activity: a countdown (whichever of focus / quick ends first)
    if let Some(t) = live_timer(data.timer, data.quick) {
        let frac = t.progress();
        let rc = x + 22.0;
        let col = if t.is_break {
            EMERALD
        } else if t.quick {
            VIOLET
        } else {
            SKY
        };
        d2d.draw_circle(rc, cy, 7.5, rgba(255, 255, 255, 0.15), 2.2);
        d2d.draw_arc_ring(rc, cy, 7.5, -90.0, (1.0 - frac) * 360.0, col, 2.2);
        d2d.draw_text(
            &t.label,
            x + 36.0,
            y,
            w * 0.5 - 36.0,
            h,
            TEXT_SECONDARY,
            &d2d.font_small,
            0,
        );
        d2d.draw_text(
            &t.formatted_remaining(),
            x + w * 0.5,
            y,
            w * 0.5 - 16.0,
            h,
            col,
            &d2d.font_semibold,
            2,
        );
        return;
    }

    // Live activity: stopwatch (the ring sweeps once a minute)
    if data.stopwatch.running {
        let rc = x + 22.0;
        let el = data.stopwatch.elapsed();
        let sweep = (el.as_secs_f32() % 60.0) / 60.0;
        d2d.draw_circle(rc, cy, 7.5, rgba(255, 255, 255, 0.15), 2.2);
        d2d.draw_arc_ring(rc, cy, 7.5, -90.0, sweep * 360.0, AMBER, 2.2);
        d2d.draw_text(
            "Stopwatch",
            x + 36.0,
            y,
            w * 0.5 - 36.0,
            h,
            TEXT_SECONDARY,
            &d2d.font_small,
            0,
        );
        d2d.draw_text(
            &format_clock(el),
            x + w * 0.5,
            y,
            w * 0.5 - 16.0,
            h,
            AMBER,
            &d2d.font_semibold,
            2,
        );
        return;
    }

    // Live activity: music
    if data.media.has_track() && data.media.is_playing {
        let art = Rect::new(x + 10.0, cy - 11.0, 22.0, 22.0);
        // A soft halo of the cover colour behind the art.
        d2d.fill_glow(
            art.cx(),
            art.cy(),
            20.0,
            14.0,
            with_alpha(data.accent(), 0.28),
        );
        draw_art(d2d, data, art, 8.0);
        // Same gutter on both sides so the text is centred on the island.
        const GUTTER: f32 = 46.0;
        let tw = w - 2.0 * GUTTER;
        if !draw_lyric_ticker(
            d2d,
            data,
            x + GUTTER,
            y,
            tw,
            h,
            {
                let m = f32::from_bits(
                    crate::state::MAX_ISLAND_W.load(std::sync::atomic::Ordering::Relaxed),
                );
                let full = cfg.expanded_width + 36.0;
                (if m >= 252.0 { m.min(full) } else { full }) - 2.0 * GUTTER - 10.0
            },
        ) {
            draw_swap_text(
                d2d,
                data,
                &data.media.title,
                data.prev_title,
                x + GUTTER,
                y,
                tw,
                h,
                TEXT_PRIMARY,
                d2d.lyric_font(),
                1,
            );
        }
        draw_spectrum(
            d2d,
            x + w - 38.0,
            cy,
            5,
            2.8,
            2.2,
            14.0,
            data.anim_t,
            true,
            data.accent(),
        );
        return;
    }

    // Idle: clock | mascot or status ring | battery / discord
    d2d.draw_text(
        &clock_hhmm(),
        x + 16.0,
        y,
        60.0,
        h,
        TEXT_PRIMARY,
        &d2d.font_semibold,
        0,
    );

    let mcx = x + w * 0.5;
    // With the mascot in the centre, the progress ring sits small beside the clock.
    let (rcx, rr) = if cfg.mascot_enabled {
        (x + 70.0, 6.0)
    } else {
        (mcx, 11.0)
    };
    match cfg.status_ring {
        0 => {
            let ratio =
                (data.water.taken_ml as f32 / data.water.goal_ml.max(1) as f32).clamp(0.0, 1.0);
            if ratio > 0.0 {
                d2d.draw_circle(rcx, cy, rr, rgba(255, 255, 255, 0.10), 1.6);
                d2d.draw_arc_ring(rcx, cy, rr, -90.0, ratio * 360.0, WATER_CYAN, 1.6);
            }
        }
        1 => {
            let total = data.open_tasks + data.done_tasks;
            if total > 0 {
                let ratio = data.done_tasks as f32 / total as f32;
                d2d.draw_circle(rcx, cy, rr, rgba(255, 255, 255, 0.10), 1.6);
                d2d.draw_arc_ring(rcx, cy, rr, -90.0, ratio * 360.0, EMERALD, 1.6);
            }
        }
        _ => {}
    }
    if cfg.mascot_enabled {
        draw_mascot_eyes(d2d, mcx, cy, sm.mascot_mood, sm.look_x);
    }

    if data.discord.in_voice() {
        let c = if data.discord.muted { ROSE } else { EMERALD };
        draw_icon_mic(d2d, x + w - 24.0, cy, 6.5, c, data.discord.muted);
    } else if let Some(p) = data.power {
        d2d.draw_text(
            &format!("{}%", p.pct),
            x + w - 78.0,
            y,
            40.0,
            h,
            TEXT_SECONDARY,
            &d2d.font_small,
            2,
        );
        draw_battery_glyph(d2d, x + w - 36.0, cy, 20.0, p.pct, p.charging);
    } else if data.media.has_track() {
        // Paused track: tiny art so music is one hover away.
        draw_art(
            d2d,
            data,
            Rect::new(x + w - 32.0, cy - 9.0, 18.0, 18.0),
            5.0,
        );
    }
}

/// Whether the collapsed bar should show the live lyric line.
pub fn lyric_ticker_active(data_lyrics: &LyricsResult, show: bool, playing: bool) -> bool {
    show && playing && !data_lyrics.synced.is_empty()
}

/// `text` shortened at a word boundary (with "…") so it fits `max_w`; never cuts a word in half
/// unless a single word is wider than the space.
pub fn fit_text(
    d2d: &D2dRenderer,
    text: &str,
    font: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    max_w: f32,
) -> String {
    if d2d.measure_text(text, font) <= max_w {
        return text.to_string();
    }
    let ends: Vec<usize> = text
        .char_indices()
        .filter(|(_, c)| c.is_whitespace())
        .map(|(i, _)| i)
        .collect();
    for &e in ends.iter().rev() {
        let cand = format!(
            "{}…",
            text[..e].trim_end_matches(|c: char| c.is_whitespace() || ",;:-–—".contains(c))
        );
        if d2d.measure_text(&cand, font) <= max_w {
            return cand;
        }
    }
    let mut cut: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    while let Some(i) = cut.pop() {
        let cand = format!("{}…", &text[..i]);
        if i == 0 || d2d.measure_text(&cand, font) <= max_w {
            return cand;
        }
    }
    text.to_string()
}

/// Splits a lyric that is too wide for one line into two balanced lines (at a space).
/// `None` for the second line means the text fits on one.
pub fn wrap_lyric(
    d2d: &D2dRenderer,
    text: &str,
    font: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    max_w: f32,
) -> (String, Option<String>) {
    if d2d.measure_text(text, font) <= max_w {
        return (text.to_string(), None);
    }
    let spaces: Vec<usize> = text
        .char_indices()
        .filter(|(_, c)| c.is_whitespace())
        .map(|(i, _)| i)
        .collect();
    let mut best: Option<(f32, usize)> = None;
    for &i in &spaces {
        let (a, b) = (text[..i].trim_end(), text[i..].trim_start());
        if a.is_empty() || b.is_empty() {
            continue;
        }
        let worst = d2d.measure_text(a, font).max(d2d.measure_text(b, font));
        if best.is_none_or(|(w, _)| worst < w) {
            best = Some((worst, i));
        }
    }
    match best {
        Some((_, i)) => (
            text[..i].trim_end().to_string(),
            Some(fit_text(d2d, text[i..].trim_start(), font, max_w)),
        ),
        None => (fit_text(d2d, text, font, max_w), None),
    }
}

/// Pixels of `text` that have been "sung" `t` seconds into a line lasting `span` seconds.
/// Words get time in proportion to their length, so the lit edge sweeps word by word.
fn karaoke_px(
    d2d: &D2dRenderer,
    text: &str,
    font: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    t: f64,
    span: f64,
) -> f32 {
    let mut words: Vec<(usize, usize)> = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            if let Some(s) = start.take() {
                words.push((s, i));
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        words.push((s, text.len()));
    }
    if words.is_empty() {
        return 0.0;
    }
    // Singers rarely fill the whole gap before the next line.
    // Singers start a beat after the timestamp and rarely fill the whole gap, and the lit
    // edge must trail the voice rather than run ahead of it.
    let t = t - 0.12;
    let sing = (span * 0.74).clamp(0.8, 12.0);
    let weights: Vec<f32> = words
        .iter()
        .map(|&(s, e)| text[s..e].chars().count() as f32 + 1.2)
        .collect();
    let total: f32 = weights.iter().sum();
    let p = ((t / sing) as f32).clamp(0.0, 1.0) * total;
    let mut acc = 0.0;
    for (k, &(s, e)) in words.iter().enumerate() {
        if p <= acc + weights[k] {
            let f = ((p - acc) / weights[k]).clamp(0.0, 1.0);
            let x0 = d2d.measure_text(&text[..s], font);
            let x1 = d2d.measure_text(&text[..e], font);
            return x0 + (x1 - x0) * f;
        }
        acc += weights[k];
    }
    d2d.measure_text(text, font)
}

/// Current synced lyric line, sliding up and crossfading as lines change.
/// Returns false when there is nothing to show (caller falls back to the title).
/// `max_w` is the widest text the island will ever grow to fit; lines are trimmed to it (not to
/// the live, still-gliding width) so a long line is never cropped and then suddenly restored.
fn draw_lyric_ticker(
    d2d: &D2dRenderer,
    data: &ShellData<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    max_w: f32,
) -> bool {
    if !lyric_ticker_active(data.lyrics, data.show_lyrics, data.media.is_playing) {
        return false;
    }
    let lines = &data.lyrics.synced;
    // Lead slightly so the line lands as it's sung, not after.
    let pos = data.media.live_position_secs() + crate::modules::lyrics::lyric_lead();
    // (active_line_index applies the same lead itself.)
    let Some(idx) = active_line_index(lines, data.media.live_position_secs()) else {
        return false;
    };
    // Instrumental gaps show the track title instead of an empty bar.
    let text_of = |i: usize| -> String {
        let t = lines[i].text.trim();
        (if t.is_empty() {
            data.media.title.as_str()
        } else {
            t
        })
        .to_string()
    };
    // Lines wider than the island wrap onto a second row (the island grows taller).
    let split = |s: &str| wrap_lyric(d2d, s, d2d.lyric_font(), max_w);
    const DUR: f64 = 0.38;
    let p = ((pos - lines[idx].time_secs) / DUR).clamp(0.0, 1.0) as f32;
    // easeOutCubic
    let e = 1.0 - (1.0 - p).powi(3);
    let travel = h * 0.55;
    let ink = data.accent_text(0.32);
    // The island is resized to fit the line, so centre it; the box is never narrower than the
    // text, which keeps it from being ellipsised while the width is still catching up.
    // One row of text; `lit` = sung pixels (karaoke) when given.
    let row = |text: &str, bx: f32, ry: f32, bw: f32, rh: f32, col: D2D1_COLOR_F, lit: Option<f32>| {
        let font = d2d.lyric_font();
        match lit {
            Some(px) => {
                let tw = d2d.measure_text(text, font);
                d2d.draw_text(text, bx, ry, bw, rh, with_alpha(col, col.a * 0.42), font, 1);
                let left = bx + (bw - tw) * 0.5;
                d2d.push_clip(left - 2.0, ry, px + 2.0, rh);
                d2d.draw_text(text, bx, ry, bw, rh, col, font, 1);
                d2d.pop_clip();
            }
            None => d2d.draw_text(text, bx, ry, bw, rh, col, font, 1),
        }
    };
    let draw_line = |full: &str, dy: f32, col: D2D1_COLOR_F, lit: Option<f32>| {
        let font = d2d.lyric_font();
        let (text, second) = split(full);
        let text = text.as_str();
        if let Some(s2) = second {
            let hh = h * 0.5;
            let (w1, w2) = (d2d.measure_text(text, font), d2d.measure_text(&s2, font));
            let bw = (w1.max(w2) + 6.0).max(w);
            let bx = x + (w - bw) * 0.5;
            // `lit` is a fraction of the whole line here; spread it over both rows.
            let sung = lit.map(|f| f * (w1 + w2));
            row(text, bx, y + dy, bw, hh + 2.0, col, sung.map(|v| v.min(w1)));
            row(
                &s2,
                bx,
                y + dy + hh - 2.0,
                bw,
                hh + 2.0,
                col,
                sung.map(|v| (v - w1).max(0.0)),
            );
            return;
        }
        let tw0 = d2d.measure_text(text, font);
        let bw = (tw0 + 6.0).max(w);
        let bx = x + (w - bw) * 0.5;
        row(text, bx, y + dy, bw, h, col, lit);
    };
    d2d.push_clip(x, y, w, h);
    if e < 1.0 && idx > 0 {
        draw_line(
            &text_of(idx - 1),
            -travel * e,
            with_alpha(ink, (1.0 - e * 2.0).max(0.0)),
            None,
        );
    }
    let a = if idx > 0 { ((e - 0.2) / 0.8).clamp(0.0, 1.0) } else { 1.0 };
    let cur = &text_of(idx);
    let span = lines
        .get(idx + 1)
        .map(|l| l.time_secs - lines[idx].time_secs)
        .unwrap_or(5.0);
    // Only real lyric text is "sung"; the title shown in a gap stays solid.
    // Karaoke runs over the whole line (both rows when it wraps), as a fraction of its width.
    let lit = (!lines[idx].text.trim().is_empty()).then(|| {
        let font = d2d.lyric_font();
        let full = fit_text(d2d, cur, font, f32::MAX);
        let total = d2d.measure_text(&full, font).max(1.0);
        let px = karaoke_px(d2d, &full, font, pos - lines[idx].time_secs, span);
        let frac = (px / total).clamp(0.0, 1.0);
        if split(cur).1.is_some() {
            frac
        } else {
            let t1 = split(cur).0;
            frac * d2d.measure_text(&t1, font)
        }
    });
    draw_line(cur, travel * (1.0 - a), with_alpha(ink, a), lit);
    d2d.pop_clip();
    true
}

fn draw_mascot_eyes(d2d: &D2dRenderer, cx: f32, cy: f32, mood: MascotMood, look_x: f32) {
    let offset = 7.5;
    let pupil_dx = look_x * 1.4;
    match mood {
        MascotMood::Awake => {
            d2d.fill_round_rect(
                cx - offset - 2.6 + pupil_dx,
                cy - 4.2,
                5.2,
                8.4,
                2.6,
                PILL_WHITE,
            );
            d2d.fill_round_rect(
                cx + offset - 2.6 + pupil_dx,
                cy - 4.2,
                5.2,
                8.4,
                2.6,
                PILL_WHITE,
            );
        }
        MascotMood::Doze => {
            d2d.draw_line(
                cx - offset - 3.0,
                cy + 1.0,
                cx - offset + 3.0,
                cy + 1.0,
                TEXT_MUTED,
                1.8,
            );
            d2d.draw_line(
                cx + offset - 3.0,
                cy + 1.0,
                cx + offset + 3.0,
                cy + 1.0,
                TEXT_MUTED,
                1.8,
            );
            d2d.draw_text(
                "z",
                cx + offset + 5.0,
                cy - 9.0,
                10.0,
                10.0,
                TEXT_MUTED,
                &d2d.font_tiny,
                0,
            );
        }
        MascotMood::Blink => {
            d2d.draw_line(
                cx - offset - 2.6,
                cy,
                cx - offset + 2.6,
                cy,
                PILL_WHITE,
                2.0,
            );
            d2d.draw_line(
                cx + offset - 2.6,
                cy,
                cx + offset + 2.6,
                cy,
                PILL_WHITE,
                2.0,
            );
        }
        MascotMood::Wave => {
            d2d.draw_arc_ring(cx - offset, cy + 2.0, 3.6, 200.0, 140.0, PILL_WHITE, 2.0);
            d2d.draw_arc_ring(cx + offset, cy + 2.0, 3.6, 200.0, 140.0, PILL_WHITE, 2.0);
        }
    }
}

// ============================================================================
// Peeks & HUDs
// ============================================================================

fn draw_peek(
    d2d: &D2dRenderer,
    sm: &NotchStateMachine,
    data: &ShellData<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    hits: &mut UiHitMap,
) {
    hits.push(Rect::new(x, y, w, h), UiAction::ToggleExpand);
    let Some(p) = &sm.peek else {
        return;
    };
    let cy = y + h * 0.5;

    // Compact HUDs: icon | level bar | value
    match &p.kind {
        PeekKind::Volume { level, muted } => {
            draw_icon_speaker(
                d2d,
                x + 24.0,
                cy,
                7.5,
                if *muted { ROSE } else { TEXT_PRIMARY },
                *muted,
            );
            let bx = x + 44.0;
            let bw = w - 44.0 - 52.0;
            let shown = if *muted { 0.0 } else { *level };
            d2d.fill_round_rect(bx, cy - 3.0, bw, 6.0, 3.0, rgba(255, 255, 255, 0.16));
            d2d.fill_round_rect(bx, cy - 3.0, (bw * shown).max(6.0), 6.0, 3.0, PILL_WHITE);
            let label = if *muted {
                "Muted".to_string()
            } else {
                format!("{}", (level * 100.0).round() as i32)
            };
            d2d.draw_text(
                &label,
                x + w - 50.0,
                y,
                36.0,
                h,
                TEXT_SECONDARY,
                &d2d.font_semibold,
                2,
            );
            return;
        }
        PeekKind::Brightness(level) => {
            draw_icon_sun(d2d, x + 24.0, cy, 7.5, AMBER);
            let bx = x + 44.0;
            let bw = w - 44.0 - 52.0;
            d2d.fill_round_rect(bx, cy - 3.0, bw, 6.0, 3.0, rgba(255, 255, 255, 0.16));
            d2d.fill_round_rect(bx, cy - 3.0, (bw * level).max(6.0), 6.0, 3.0, AMBER);
            d2d.draw_text(
                &format!("{}", (level * 100.0).round() as i32),
                x + w - 50.0,
                y,
                36.0,
                h,
                TEXT_SECONDARY,
                &d2d.font_semibold,
                2,
            );
            return;
        }
        PeekKind::CapsLock(on) => {
            draw_icon_caps(
                d2d,
                x + 24.0,
                cy - 1.0,
                7.0,
                if *on { EMERALD } else { TEXT_MUTED },
            );
            d2d.draw_text(
                if *on { "Caps Lock On" } else { "Caps Lock Off" },
                x + 44.0,
                y,
                w - 100.0,
                h,
                TEXT_PRIMARY,
                &d2d.font_semibold,
                0,
            );
            d2d.fill_circle(
                x + w - 24.0,
                cy,
                4.0,
                if *on {
                    EMERALD
                } else {
                    rgba(255, 255, 255, 0.2)
                },
            );
            return;
        }
        _ => {}
    }

    // Rich peeks: leading visual + two lines of text
    let lead = Rect::new(x + 12.0, cy - 21.0, 42.0, 42.0);
    let mut trailing_w = 20.0;
    match &p.kind {
        PeekKind::Media => {
            draw_art(d2d, data, lead, 10.0);
            draw_spectrum(
                d2d,
                x + w - 40.0,
                cy,
                5,
                3.0,
                2.4,
                16.0,
                data.anim_t,
                data.media.is_playing,
                data.accent(),
            );
            trailing_w = 48.0;
        }
        PeekKind::Charging { pct, plugged } => {
            badge(d2d, lead, if *plugged { EMERALD } else { AMBER });
            draw_battery_glyph(d2d, lead.cx() - 11.0, lead.cy(), 22.0, *pct, *plugged);
            d2d.draw_text(
                &format!("{pct}%"),
                x + w - 70.0,
                y,
                52.0,
                h,
                if *plugged { EMERALD } else { TEXT_SECONDARY },
                &d2d.font_title,
                2,
            );
            trailing_w = 70.0;
        }
        PeekKind::LowBattery(pct) => {
            badge(d2d, lead, ROSE);
            draw_battery_glyph(d2d, lead.cx() - 11.0, lead.cy(), 22.0, *pct, false);
        }
        PeekKind::Image => {
            if let Some(bmp) = data.shot {
                d2d.fill_round_rect(
                    lead.x - 1.0,
                    lead.y - 1.0,
                    lead.w + 2.0,
                    lead.h + 2.0,
                    10.0,
                    rgba(255, 255, 255, 0.18),
                );
                d2d.draw_bitmap_rounded(bmp, lead.x, lead.y, lead.w, lead.h, 9.0, 1.0);
            } else {
                badge(d2d, lead, VIOLET);
                draw_icon_layers(d2d, lead.cx(), lead.cy(), 8.5, VIOLET);
            }
            let save = Rect::new(x + w - 70.0, cy - 14.0, 56.0, 28.0);
            button(
                d2d,
                hits,
                save,
                "Save",
                Btn::Secondary,
                UiAction::SaveClipImage,
            );
            trailing_w = 80.0;
        }
        PeekKind::Task => {
            badge(d2d, lead, EMERALD);
            draw_icon_check(d2d, lead.cx(), lead.cy(), 8.5, EMERALD);
            let snooze = Rect::new(x + w - 84.0, cy - 14.0, 70.0, 28.0);
            button(
                d2d,
                hits,
                snooze,
                "+10 min",
                Btn::Secondary,
                UiAction::SnoozeTask,
            );
            trailing_w = 94.0;
        }
        PeekKind::Download => {
            badge(d2d, lead, EMERALD);
            draw_icon_download(d2d, lead.cx(), lead.cy(), 8.5, EMERALD);
            if let Some(f) = leading_percent(&p.subtitle) {
                let rad = lead.w * 0.5 + 1.5;
                d2d.draw_circle(lead.cx(), lead.cy(), rad, rgba(255, 255, 255, 0.10), 2.5);
                d2d.draw_arc_ring(lead.cx(), lead.cy(), rad, -90.0, f * 360.0, EMERALD, 2.5);
            }
            // Whole peek reveals the file in Explorer; the pill opens it.
            hits.push(Rect::new(x, y, w, h), UiAction::RevealDownload);
            let open = Rect::new(x + w - 70.0, cy - 14.0, 56.0, 28.0);
            button(
                d2d,
                hits,
                open,
                "Open",
                Btn::Secondary,
                UiAction::OpenDownload,
            );
            trailing_w = 80.0;
        }
        kind => {
            let (col, icon): (D2D1_COLOR_F, fn(&D2dRenderer, f32, f32, f32, D2D1_COLOR_F)) =
                match kind {
                    PeekKind::Water => (WATER_CYAN, draw_icon_water),
                    PeekKind::Task => (EMERALD, draw_icon_check),
                    PeekKind::Timer => (SKY, draw_icon_timer_dial),
                    PeekKind::Layout => (VIOLET, draw_icon_keyboard),
                    PeekKind::AudioDevice(true) => (VIOLET, |d, x, y, r, c| {
                        draw_icon_headphones(d, x, y, r, c, false)
                    }),
                    PeekKind::AudioDevice(false) => {
                        (SKY, |d, x, y, r, c| draw_icon_speaker(d, x, y, r, c, false))
                    }
                    PeekKind::Download => (EMERALD, draw_icon_download),
                    PeekKind::Usb(true) => (SKY, draw_icon_usb),
                    PeekKind::Usb(false) => (TEXT_SECONDARY, draw_icon_usb),
                    PeekKind::Bluetooth(true) => (SKY, draw_icon_bluetooth),
                    PeekKind::Bluetooth(false) => (TEXT_SECONDARY, draw_icon_bluetooth),
                    PeekKind::Network {
                        kind: NetKind::Wifi,
                        up: true,
                    } => (EMERALD, draw_icon_wifi),
                    PeekKind::Network {
                        kind: NetKind::Wired,
                        up: true,
                    } => (EMERALD, draw_icon_ethernet),
                    PeekKind::Network {
                        kind: NetKind::Vpn,
                        up: true,
                    } => (VIOLET, draw_icon_shield),
                    PeekKind::Network {
                        kind: NetKind::Vpn,
                        up: false,
                    } => (AMBER, draw_icon_shield),
                    PeekKind::Network { .. } => (ROSE, draw_icon_wifi_off),
                    PeekKind::Copied => (EMERALD, draw_icon_check),
                    PeekKind::Notice => (ROSE, draw_icon_x),
                    _ => (SKY, draw_icon_widgets),
                };
            badge(d2d, lead, col);
            icon(d2d, lead.cx(), lead.cy(), 8.5, lighten(col, 0.35));
        }
    }
    let tx = x + 66.0;
    let tw = w - 66.0 - trailing_w;
    d2d.draw_text(
        &p.title,
        tx,
        cy - 19.0,
        tw,
        20.0,
        TEXT_PRIMARY,
        &d2d.font_bold,
        0,
    );
    d2d.draw_text(
        &p.subtitle,
        tx,
        cy + 1.0,
        tw,
        18.0,
        TEXT_SECONDARY,
        &d2d.font_small,
        0,
    );
}

// ============================================================================
// Expanded panel
// ============================================================================

fn tint_for_header(sm: &NotchStateMachine, data: &ShellData<'_>) -> D2D1_COLOR_F {
    panel_tint(sm, data)
}

fn draw_expanded(
    d2d: &D2dRenderer,
    sm: &NotchStateMachine,
    cfg: &AppConfig,
    data: &ShellData<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    hits: &mut UiHitMap,
) {
    let pad = 16.0;
    let ix = x + pad;
    let iw = w - pad * 2.0;

    // ---- Header: floating dock with a springy sliding highlight + settings / pin / collapse ----
    let track_y = y + 10.0;
    let track_h = 34.0;
    let track_w = iw - 112.0;
    hits.header = Some(Rect::new(ix, track_y, iw, track_h));
    glass(
        d2d,
        Rect::new(ix, track_y, track_w, track_h),
        track_h * 0.5,
        1.0,
    );

    let tabs = ExpandedTab::visible_ordered(cfg.hidden_tabs, &cfg.tab_order);
    let n = tabs.len();
    // tab_pos lives in full-list index space; squeeze it into the visible list's.
    let vis_idx: Vec<f32> = tabs
        .iter()
        .map(|t| sm.tab_order.iter().position(|a| a == t).unwrap_or(0) as f32)
        .collect();
    let pos = {
        let p = sm.tab_pos.value;
        let mut out = (n - 1) as f32;
        if p <= vis_idx[0] {
            out = 0.0;
        } else {
            for k in 0..n - 1 {
                if p <= vis_idx[k + 1] {
                    out = k as f32 + (p - vis_idx[k]) / (vis_idx[k + 1] - vis_idx[k]).max(0.001);
                    break;
                }
            }
        }
        out
    };
    let active_w = 104.0_f32;
    let inactive_w = (track_w - 8.0 - active_w) / (n as f32 - 1.0);
    // Weight of each tab = how much the sliding highlight sits on it (two neighbours mid-slide).
    let in_settings = sm.active_tab == ExpandedTab::Settings;
    let weight = |i: usize| -> f32 {
        if in_settings {
            0.0
        } else {
            (1.0 - (pos - i as f32).abs()).clamp(0.0, 1.0)
        }
    };
    let widths: Vec<f32> = (0..n)
        .map(|i| inactive_w + (active_w - inactive_w) * weight(i))
        .collect();
    let mut lefts = Vec::with_capacity(n);
    let mut cur_x = ix + 4.0;
    for wd in &widths {
        lefts.push(cur_x);
        cur_x += wd;
    }
    // Highlight: weighted blend of the tabs it is moving between.
    let tot: f32 = (0..n).map(weight).sum();
    if tot > 0.01 {
        let hl_x: f32 = (0..n).map(|i| weight(i) * lefts[i]).sum::<f32>() / tot;
        let hl_w: f32 = (0..n).map(|i| weight(i) * widths[i]).sum::<f32>() / tot;
        let hr = Rect::new(hl_x, track_y + 3.0, hl_w, track_h - 6.0);
        d2d.fill_glow(
            hr.cx(),
            hr.cy() + 4.0,
            hr.w * 0.8,
            hr.h * 1.2,
            with_alpha(tint_for_header(sm, data), 0.30 * tot.min(1.0)),
        );
        d2d.fill_round_rect_v(
            hr.x,
            hr.y,
            hr.w,
            hr.h,
            hr.h * 0.5,
            rgba(255, 255, 255, 0.28 * tot.min(1.0)),
            rgba(255, 255, 255, 0.13 * tot.min(1.0)),
        );
        d2d.draw_round_rect_v(
            hr.x,
            hr.y,
            hr.w,
            hr.h,
            hr.h * 0.5,
            rgba(255, 255, 255, 0.38 * tot.min(1.0)),
            rgba(255, 255, 255, 0.06 * tot.min(1.0)),
            1.0,
        );
    }
    for (i, tab) in tabs.iter().copied().enumerate() {
        let wgt = weight(i);
        let r = Rect::new(lefts[i], track_y + 3.0, widths[i], track_h - 6.0);
        let hov = hits.hovered(r);
        if wgt < 0.3 && hov {
            d2d.fill_round_rect(
                r.x + 1.0,
                r.y,
                r.w - 2.0,
                r.h,
                r.h * 0.5,
                rgba(255, 255, 255, 0.07),
            );
        }
        let col = if wgt > 0.5 || hov {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        };
        let icx = r.cx() + (r.x + 19.0 - r.cx()) * wgt;
        let icy = r.cy();
        match tab {
            ExpandedTab::Today => draw_icon_today(d2d, icx, icy, 7.0, col),
            ExpandedTab::Media => draw_icon_music(d2d, icx, icy, 7.0, col),
            ExpandedTab::Water => draw_icon_water(d2d, icx, icy, 7.0, col),
            ExpandedTab::Timer => draw_icon_timer_dial(d2d, icx, icy, 7.0, col),
            ExpandedTab::Tasks => draw_icon_tasks_list(d2d, icx, icy, 7.0, col),
            ExpandedTab::Shelf => draw_icon_shelf_folder(d2d, icx, icy, 7.0, col),
            ExpandedTab::HUD => draw_icon_sliders_hud(d2d, icx, icy, 7.0, col),
            ExpandedTab::Discord => draw_icon_headphones(d2d, icx, icy, 7.0, col, false),
            ExpandedTab::Settings => draw_icon_gear(d2d, icx, icy, 7.0, col),
        }
        if wgt > 0.25 {
            let a = ((wgt - 0.25) / 0.75).clamp(0.0, 1.0);
            d2d.draw_text(
                tab.label(),
                r.x + 33.0,
                r.y,
                r.w - 36.0,
                r.h,
                with_alpha(TEXT_PRIMARY, a),
                &d2d.font_semibold,
                0,
            );
        }
        // Small badges: open tasks / shelf count
        let badge = match tab {
            ExpandedTab::Tasks if wgt < 0.3 && data.open_tasks > 0 => true,
            ExpandedTab::Shelf if wgt < 0.3 && !data.shelf.is_empty() => true,
            _ => false,
        };
        if badge {
            d2d.fill_circle(r.cx() + 8.0, r.y + 6.0, 3.2, rgba(8, 10, 18, 1.0));
            d2d.fill_circle(r.cx() + 8.0, r.y + 6.0, 2.6, SKY);
        }
        hits.push(r, UiAction::SelectTab(tab));
    }

    let by_btn = track_y + track_h * 0.5;
    let bx0 = x + w - pad - 14.0;
    icon_button(
        d2d,
        hits,
        bx0,
        by_btn,
        14.0,
        false,
        UiAction::Collapse,
        |d, cx, cy, c| draw_icon_chevron_up(d, cx, cy, 5.5, c),
    );
    icon_button(
        d2d,
        hits,
        bx0 - 34.0,
        by_btn,
        14.0,
        sm.pinned_open,
        UiAction::TogglePin,
        |d, cx, cy, c| draw_icon_pin(d, cx, cy, 5.5, c, false),
    );
    icon_button(
        d2d,
        hits,
        bx0 - 68.0,
        by_btn,
        14.0,
        in_settings,
        if in_settings {
            UiAction::SelectTab(ExpandedTab::Today)
        } else {
            UiAction::SelectTab(ExpandedTab::Settings)
        },
        |d, cx, cy, c| draw_icon_gear(d, cx, cy, 5.8, c),
    );

    // ---- Body ----
    let body = Rect::new(ix, track_y + track_h + 12.0, iw, 0.0);
    let body = Rect {
        h: (y + h - 14.0 - body.y).max(100.0),
        ..body
    };
    match sm.active_tab {
        ExpandedTab::Today => draw_home_tab(d2d, cfg, data, body, hits),
        ExpandedTab::Media => draw_music_tab(d2d, data, body, hits),
        ExpandedTab::Tasks => draw_tasks_tab(d2d, data, body, hits),
        ExpandedTab::Timer => draw_timer_tab(d2d, data, body, hits),
        ExpandedTab::Water => draw_water_tab(d2d, data, body, hits),
        ExpandedTab::Shelf => draw_shelf_tab(d2d, data, body, hits),
        ExpandedTab::HUD => draw_controls_tab(d2d, data, body, hits),
        ExpandedTab::Discord => draw_discord_tab(d2d, data, body, hits),
        // Settings open in their own window; this tab is never selected.
        ExpandedTab::Settings => {}
    }
}

// ---- Home ----------------------------------------------------------------

fn greeting() -> &'static str {
    match local_now().wHour {
        5..=11 => "Good morning",
        12..=16 => "Good afternoon",
        17..=21 => "Good evening",
        _ => "Good night",
    }
}

/// A small progress ring with a value and caption beside it.
fn stat_ring(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    r: Rect,
    frac: f32,
    col: D2D1_COLOR_F,
    value: &str,
    label: &str,
    action: UiAction,
) {
    let hov = hits.hovered(r);
    if hov {
        d2d.fill_round_rect(
            r.x - 3.0,
            r.y - 3.0,
            r.w + 6.0,
            r.h + 6.0,
            12.0,
            rgba(255, 255, 255, 0.06),
        );
    }
    let rc = (r.x + 17.0, r.cy());
    d2d.draw_circle(rc.0, rc.1, 14.0, rgba(255, 255, 255, 0.10), 3.6);
    d2d.draw_arc_ring(
        rc.0,
        rc.1,
        14.0,
        -90.0,
        frac.clamp(0.0, 1.0) * 360.0,
        col,
        3.6,
    );
    if frac > 0.02 {
        d2d.fill_glow(rc.0, rc.1, 20.0, 20.0, with_alpha(col, 0.18));
    }
    d2d.draw_text(
        value,
        r.x + 38.0,
        r.y + 2.0,
        r.w - 38.0,
        18.0,
        TEXT_PRIMARY,
        &d2d.font_semibold,
        0,
    );
    d2d.draw_text(
        label,
        r.x + 38.0,
        r.y + 19.0,
        r.w - 38.0,
        14.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    hits.push(r, action);
}

fn draw_home_tab(
    d2d: &D2dRenderer,
    cfg: &AppConfig,
    data: &ShellData<'_>,
    b: Rect,
    hits: &mut UiHitMap,
) {
    let show = |i: usize| cfg.home_hidden & (1 << i) == 0;
    let tab_on = |t: ExpandedTab| ExpandedTab::visible(cfg.hidden_tabs).contains(&t);
    // ---- Top row: search + greeting/clock ----
    let clock_w = if show(0) { 236.0 } else { 0.0 };
    let sr = Rect::new(
        b.x,
        b.y,
        b.w - clock_w - if show(0) { 14.0 } else { 0.0 },
        36.0,
    );
    let focused = data.focused_input == Some(0);
    let placeholder = if focused {
        "Search · 12*8, 5 km to mi, 20 usd to eur, t 20m, open notepad"
    } else {
        "Search the web"
    };
    text_input(
        d2d,
        hits,
        sr,
        data.search_text,
        placeholder,
        focused,
        0,
        38.0,
    );
    draw_icon_search(
        d2d,
        sr.x + 20.0,
        sr.cy(),
        6.0,
        if focused { SKY } else { TEXT_MUTED },
    );
    if !focused && data.search_text.is_empty() {
        d2d.draw_text(
            "Ctrl+Alt+Space",
            sr.x + sr.w - 112.0,
            sr.y,
            98.0,
            sr.h,
            TEXT_MUTED,
            &d2d.font_tiny,
            2,
        );
    }
    if show(0) {
        // Clock on the right, greeting + date stacked beside it with a divider between.
        let cr = Rect::new(b.x + b.w - clock_w, b.y, clock_w, 36.0);
        d2d.draw_text(
            &clock_hhmm(),
            cr.x + cr.w - 76.0,
            cr.y,
            76.0,
            cr.h,
            TEXT_PRIMARY,
            &d2d.font_title,
            2,
        );
        d2d.fill_round_rect(
            cr.x + cr.w - 90.0,
            cr.y + 7.0,
            1.0,
            22.0,
            0.5,
            rgba(255, 255, 255, 0.14),
        );
        d2d.draw_text(
            greeting(),
            cr.x,
            cr.y + 1.0,
            cr.w - 102.0,
            18.0,
            TEXT_PRIMARY,
            &d2d.font_semibold,
            2,
        );
        d2d.draw_text(
            &long_date(),
            cr.x,
            cr.y + 19.0,
            cr.w - 102.0,
            16.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            2,
        );
    }

    let top = b.y + 46.0;
    let hgt = b.h - 46.0;
    let gap = 10.0;
    let rings_on = [
        show(2) && tab_on(ExpandedTab::Tasks),
        show(3) && tab_on(ExpandedTab::Water),
        show(4) && tab_on(ExpandedTab::Timer),
    ];
    let sec_on = [show(1), rings_on.iter().any(|v| *v), show(5)];
    let n_on = sec_on.iter().filter(|v| **v).count();
    // The two halves adapt: whichever is switched off hands its space to the other.
    let dc_on = cfg.home_discord;
    let (left_w, right_w) = match (show(6), n_on > 0 || dc_on) {
        (true, true) => ((b.w - gap) * 0.46, b.w - (b.w - gap) * 0.46 - gap),
        (true, false) => (b.w, 0.0),
        (false, true) => (0.0, b.w),
        (false, false) => (0.0, 0.0),
    };
    let left = Rect::new(b.x, top, left_w, hgt);
    let mut right = Rect::new(
        if left_w > 0.0 {
            left.x + left.w + gap
        } else {
            b.x
        },
        top,
        right_w,
        hgt,
    );
    // Optional Discord card: pinned to the bottom of the right column (or alone at the top).
    let dc_rect = if dc_on && right.w > 0.0 {
        if n_on > 0 {
            right.h -= 52.0;
            Some(Rect::new(right.x, top + hgt - 44.0, right.w, 44.0))
        } else {
            Some(Rect::new(right.x, top, right.w, 44.0))
        }
    } else {
        None
    };

    // ---- Left: now playing (cover bleeds in from the right edge), or the day ----
    if left.w > 0.0 {
        card(d2d, left);
    }
    if left.w <= 0.0 {
    } else if data.media.has_track() {
        if let Some(bmp) = data.art {
            let bw = (left.h * 1.25).max(left.w * 0.4).min(left.w);
            // Cover fades in from the left edge of its area: strips with rising opacity.
            let n = 24;
            for i in 0..n {
                let t = (i as f32 + 0.5) / n as f32;
                let a = 0.30 * t * t * (3.0 - 2.0 * t);
                let x0 = left.x + left.w - bw;
                let sx = (x0 + bw * i as f32 / n as f32).round();
                let ex = (x0 + bw * (i + 1) as f32 / n as f32).round();
                d2d.push_clip_aliased(sx, left.y, ex - sx, left.h);
                d2d.draw_bitmap_rounded(bmp, left.x + left.w - bw, left.y, bw, left.h, 20.0, a);
                d2d.pop_clip();
            }
            card(d2d, left);
        }
        let art = Rect::new(left.x + 14.0, left.y + 14.0, 64.0, 64.0);
        d2d.fill_glow(
            art.cx(),
            art.cy() + 4.0,
            70.0,
            56.0,
            with_alpha(data.accent(), 0.30),
        );
        draw_art(d2d, data, art, 14.0);
        hits.push(art, UiAction::SelectTab(ExpandedTab::Media));
        let tx = art.x + art.w + 12.0;
        let tw = left.x + left.w - tx - 12.0;
        let from = if data.sp_ctl {
            crate::modules::spotify::playing_from(data.spotify)
        } else {
            None
        };
        let src_line = match &from {
            Some(n) => format!("{}  ·  {}", data.media.source_name, n),
            None => data.media.source_name.clone(),
        };
        let src_line = fit_text(d2d, &src_line, &d2d.font_tiny, tw);
        d2d.draw_text(
            &src_line,
            tx,
            art.y + 1.0,
            tw,
            14.0,
            data.accent(),
            &d2d.font_tiny,
            0,
        );
        draw_swap_text(
            d2d,
            data,
            &data.media.title,
            data.prev_title,
            tx,
            art.y + 15.0,
            tw,
            22.0,
            TEXT_PRIMARY,
            &d2d.font_bold,
            0,
        );
        draw_swap_text(
            d2d,
            data,
            &data.media.artist,
            data.prev_artist,
            tx,
            art.y + 38.0,
            tw,
            18.0,
            TEXT_SECONDARY,
            &d2d.font_small,
            0,
        );
        draw_spectrum(
            d2d,
            tx,
            art.y + 64.0,
            5,
            3.0,
            2.6,
            12.0,
            data.anim_t,
            data.media.is_playing,
            data.accent(),
        );
        if data.sp_ctl {
            let sp = data.spotify;
            let ry = art.y + 63.0;
            let x0 = tx + tw - 11.0;
            let liked = sp.liked == Some(true);
            icon_button(
                d2d,
                hits,
                x0,
                ry,
                11.0,
                liked,
                UiAction::SpLike,
                |d, x, y, c| draw_icon_heart(d, x, y, 5.6, if liked { ROSE } else { c }, liked),
            );
        }

        let sl = Rect::new(left.x + 16.0, art.y + art.h + 10.0, left.w - 32.0, 10.0);
        let pos = data.media.live_position_secs();
        let dur = data.media.duration_secs;
        if dur > 0.0 {
            let ratio = data.seek_preview.unwrap_or((pos / dur) as f32);
            slider_thin(d2d, hits, sl, ratio, data.accent(), SLIDER_SEEK, 0);
        }
        let cy = sl.y + 42.0;
        // Volume row along the bottom: the player's own volume, else the PC master volume.
        {
            let vy = left.y + left.h - 21.0;
            let (shown, muted, id, mute_action) = match data.src_vol {
                Some((v, m)) => (
                    if m { 0.0 } else { v },
                    m,
                    SLIDER_SRC,
                    Some(UiAction::ToggleSourceMute),
                ),
                None => (
                    if data.master_muted {
                        0.0
                    } else {
                        data.master_vol
                    },
                    data.master_muted,
                    SLIDER_VOLUME,
                    None,
                ),
            };
            let ir = Rect::new(left.x + 14.0, vy - 11.0, 22.0, 22.0);
            let hov = hits.hovered(ir);
            draw_icon_speaker(
                d2d,
                ir.cx(),
                ir.cy(),
                5.6,
                if muted {
                    ROSE
                } else if hov {
                    TEXT_PRIMARY
                } else {
                    TEXT_SECONDARY
                },
                muted,
            );
            if let Some(a) = mute_action {
                hits.push(ir, a);
            }
            slider_thin(
                d2d,
                hits,
                Rect::new(left.x + 44.0, vy - 5.0, left.w - 44.0 - 46.0, 10.0),
                shown,
                data.accent(),
                id,
                0,
            );
            d2d.draw_text(
                &format!("{}", (shown * 100.0).round() as i32),
                left.x + left.w - 40.0,
                vy - 8.0,
                28.0,
                16.0,
                TEXT_MUTED,
                &d2d.font_tiny,
                2,
            );
        }
        let mid = left.cx();
        icon_button(
            d2d,
            hits,
            mid - 48.0,
            cy,
            16.0,
            false,
            UiAction::MediaPrev,
            |d, x, y, c| draw_icon_prev(d, x, y, 6.0, c),
        );
        let play = Rect::new(mid - 20.0, cy - 20.0, 40.0, 40.0);
        d2d.fill_glow(
            play.cx(),
            play.cy() + 3.0,
            34.0,
            28.0,
            with_alpha(data.accent(), 0.32),
        );
        d2d.fill_circle(
            play.cx(),
            play.cy(),
            20.0,
            if hits.hovered(play) {
                rgba(255, 255, 255, 1.0)
            } else {
                PILL_WHITE
            },
        );
        if data.media.is_playing {
            draw_icon_pause(d2d, play.cx(), play.cy(), 7.5, ICON_ON_WHITE);
        } else {
            draw_icon_play(d2d, play.cx() + 1.0, play.cy(), 7.5, ICON_ON_WHITE);
        }
        hits.push(play, UiAction::MediaTogglePlay);
        icon_button(
            d2d,
            hits,
            mid + 48.0,
            cy,
            16.0,
            false,
            UiAction::MediaNext,
            |d, x, y, c| draw_icon_next(d, x, y, 6.0, c),
        );
        if data.sp_ctl {
            let (sp, accent) = (data.spotify, data.accent());
            icon_button(
                d2d,
                hits,
                left.x + 30.0,
                cy,
                13.0,
                sp.shuffle,
                UiAction::SpShuffle,
                |d, x, y, c| draw_icon_shuffle(d, x, y, 6.0, if sp.shuffle { accent } else { c }),
            );
            icon_button(
                d2d,
                hits,
                left.x + left.w - 30.0,
                cy,
                13.0,
                sp.repeat > 0,
                UiAction::SpRepeat,
                |d, x, y, c| {
                    draw_icon_repeat(
                        d,
                        x,
                        y,
                        6.0,
                        if sp.repeat > 0 { accent } else { c },
                        sp.repeat == 2,
                    )
                },
            );
        }
    } else {
        let t = local_now();
        let frac = (t.wHour as f32 * 60.0 + t.wMinute as f32) / 1440.0;
        d2d.fill_glow(
            left.x + 50.0,
            left.y + 52.0,
            110.0,
            90.0,
            with_alpha(SKY, 0.10),
        );
        d2d.draw_text(
            &clock_hhmm(),
            left.x + 18.0,
            left.y + 18.0,
            left.w - 36.0,
            50.0,
            TEXT_PRIMARY,
            &d2d.font_hero,
            0,
        );
        d2d.draw_text(
            &long_date(),
            left.x + 18.0,
            left.y + 70.0,
            left.w - 36.0,
            20.0,
            TEXT_SECONDARY,
            &d2d.font_small,
            0,
        );
        let pr = Rect::new(left.x + 18.0, left.y + 106.0, left.w - 36.0, 6.0);
        d2d.fill_round_rect(pr.x, pr.y, pr.w, pr.h, 3.0, rgba(255, 255, 255, 0.10));
        d2d.fill_round_rect_diag(pr.x, pr.y, (pr.w * frac).max(6.0), pr.h, 3.0, SKY, VIOLET);
        d2d.draw_text(
            &format!("{}% of the day", (frac * 100.0) as u32),
            left.x + 18.0,
            pr.y + 10.0,
            left.w - 36.0,
            16.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            0,
        );
        d2d.draw_text(
            "Play something and it lands here",
            left.x + 18.0,
            left.y + left.h - 34.0,
            left.w - 36.0,
            18.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            0,
        );
    }

    // ---- Right column: week strip, gauges, quick launch (each can be switched off) ----
    let base_h = [86.0_f32, 58.0, 0.0];
    let mut heights = [0.0_f32; 3];
    let mut used = 0.0;
    for k in 0..3 {
        if sec_on[k] {
            heights[k] = if k == 2 { 0.0 } else { base_h[k] };
            used += heights[k];
        }
    }
    let spare = right.h - used - 8.0 * (n_on.max(1) as f32 - 1.0);
    // Quick launch takes what is left; without it the last card grows instead.
    if sec_on[2] {
        heights[2] = spare.max(48.0);
    } else if let Some(k) = (0..2).rev().find(|k| sec_on[*k]) {
        heights[k] += spare;
    }
    let mut cy0 = right.y;
    let mut slot = |k: usize| -> Option<Rect> {
        if !sec_on[k] {
            return None;
        }
        let r = Rect::new(right.x, cy0, right.w, heights[k]);
        cy0 += heights[k] + 8.0;
        Some(r)
    };
    let (rt, rg, rb) = (slot(0), slot(1), slot(2));
    if let Some(dr) = dc_rect {
        draw_discord_card(d2d, hits, data, dr);
    }
    if n_on == 0 && left.w <= 0.0 && !dc_on {
        card(d2d, Rect::new(b.x, top, b.w, hgt));
        d2d.draw_text(
            "Nothing here — switch items on in Settings",
            b.x,
            top,
            b.w,
            hgt,
            TEXT_MUTED,
            &d2d.font_small,
            1,
        );
    }

    if let Some(rt) = rt {
        card(d2d, rt);
        let t = local_now();
        let wd = ((t.wDayOfWeek as usize) + 6) % 7; // Monday = 0
        let days = ["M", "T", "W", "T", "F", "S", "S"];
        let cell = (rt.w - 24.0) / 7.0;
        let oy = ((rt.h - 86.0) * 0.5).max(0.0);
        for (i, d) in days.iter().enumerate() {
            let cx = rt.x + 12.0 + i as f32 * cell;
            if i == wd {
                d2d.fill_glow(
                    cx + cell * 0.5,
                    rt.y + oy + 21.0,
                    22.0,
                    18.0,
                    with_alpha(VIOLET, 0.35),
                );
                d2d.fill_round_rect_v(
                    cx + 4.0,
                    rt.y + oy + 10.0,
                    cell - 8.0,
                    22.0,
                    11.0,
                    rgba(255, 255, 255, 1.0),
                    rgba(222, 226, 246, 1.0),
                );
            }
            d2d.draw_text(
                d,
                cx,
                rt.y + oy + 10.0,
                cell,
                22.0,
                if i == wd { ICON_ON_WHITE } else { TEXT_MUTED },
                &d2d.font_semibold,
                1,
            );
        }
        let row_y = rt.y + oy + 44.0;
        if let Some(task) = data.next_task {
            d2d.fill_round_rect_v(
                rt.x + 12.0,
                row_y,
                62.0,
                24.0,
                12.0,
                with_alpha(SKY, 0.30),
                with_alpha(SKY, 0.14),
            );
            d2d.draw_text(
                &task.due_text(),
                rt.x + 12.0,
                row_y,
                62.0,
                24.0,
                lighten(SKY, 0.3),
                &d2d.font_semibold,
                1,
            );
            d2d.draw_text(
                &task.title,
                rt.x + 84.0,
                row_y,
                rt.w - 96.0,
                24.0,
                TEXT_PRIMARY,
                &d2d.font_small,
                0,
            );
        } else {
            d2d.draw_text(
                "Nothing scheduled — enjoy the day",
                rt.x + 14.0,
                row_y,
                rt.w - 28.0,
                24.0,
                TEXT_SECONDARY,
                &d2d.font_small,
                0,
            );
        }
    }

    if let Some(rg) = rg {
        card(d2d, rg);
        let water_frac = data.water.taken_ml as f32 / data.water.goal_ml.max(1) as f32;
        let total = (data.open_tasks + data.done_tasks).max(1);
        let (focus_val, focus_lbl, focus_frac) = match live_timer(data.timer, data.quick) {
            Some(t) => (
                t.formatted_remaining(),
                if t.quick { "timer" } else { "focusing" },
                1.0 - t.progress(),
            ),
            None if data.stopwatch.running => (
                format_clock(data.stopwatch.elapsed()),
                "stopwatch",
                (data.stopwatch.elapsed().as_secs_f32() % 60.0) / 60.0,
            ),
            None => (format!("{}m", data.timer.focus_secs / 60), "focus", 0.0),
        };
        let cells: [(f32, D2D1_COLOR_F, String, &str, UiAction); 3] = [
            (
                data.done_tasks as f32 / total as f32,
                EMERALD,
                format!("{}", data.open_tasks),
                "tasks left",
                UiAction::SelectTab(ExpandedTab::Tasks),
            ),
            (
                water_frac,
                WATER_CYAN,
                format!("{}%", (water_frac * 100.0).round() as u32),
                "hydrated",
                UiAction::SelectTab(ExpandedTab::Water),
            ),
            (
                focus_frac,
                SKY,
                focus_val,
                focus_lbl,
                UiAction::SelectTab(ExpandedTab::Timer),
            ),
        ];
        let shown: Vec<_> = cells
            .iter()
            .enumerate()
            .filter(|(i, _)| rings_on[*i])
            .map(|(_, c)| c)
            .collect();
        let cw = (rg.w - 16.0) / shown.len().max(1) as f32;
        for (i, (f, c, v, l, a)) in shown.iter().enumerate() {
            stat_ring(
                d2d,
                hits,
                Rect::new(rg.x + 10.0 + i as f32 * cw, rg.cy() - 17.0, cw - 8.0, 34.0),
                *f,
                *c,
                v,
                l,
                *a,
            );
        }
    }

    // ---- Quick launch ----
    if let Some(rb) = rb {
        card(d2d, rb);
        if data.focused_input == Some(2) {
            let ir = Rect::new(rb.x + 10.0, rb.cy() - 15.0, rb.w - 20.0, 30.0);
            text_input(
                d2d,
                hits,
                ir,
                data.app_input,
                "App path, URL or folder — Enter to pin",
                true,
                2,
                14.0,
            );
        } else {
            // Chips wrap into rows; the block is centred in the card, the "+" follows the last chip.
            let max_x = rb.x + rb.w - 10.0;
            let widths: Vec<f32> = data
                .shortcuts
                .iter()
                .map(|sc| d2d.measure_text(&sc.name, &d2d.font_small).min(110.0) + 42.0)
                .collect();
            let mut pos: Vec<(f32, usize)> = Vec::new(); // (x offset, row)
            let (mut cx, mut row) = (0.0_f32, 0usize);
            let avail = max_x - (rb.x + 10.0);
            for w in widths.iter().copied().chain(std::iter::once(34.0)) {
                if cx > 0.0 && cx + w > avail {
                    cx = 0.0;
                    row += 1;
                }
                pos.push((cx, row));
                cx += w + 8.0;
            }
            let rows = row + 1;
            let block_h = rows as f32 * 40.0 - 8.0;
            let tall = rb.h > 90.0;
            if tall {
                d2d.draw_text(
                    "Quick launch",
                    rb.x + 14.0,
                    rb.y + 10.0,
                    160.0,
                    16.0,
                    TEXT_MUTED,
                    &d2d.font_tiny,
                    0,
                );
                d2d.draw_text(
                    "Click + to pin an app, folder or link",
                    rb.x + 14.0,
                    rb.y + rb.h - 26.0,
                    rb.w - 28.0,
                    16.0,
                    TEXT_MUTED,
                    &d2d.font_tiny,
                    0,
                );
            }
            let y0 = if tall {
                rb.y + 36.0
            } else {
                rb.y + ((rb.h - block_h) * 0.5).max(8.0)
            };
            for (i, sc) in data.shortcuts.iter().enumerate() {
                let (ox, orow) = pos[i];
                if (y0 + orow as f32 * 40.0 + 32.0) > rb.y + rb.h - if tall { 30.0 } else { 0.0 } {
                    break;
                }
                let r = Rect::new(rb.x + 10.0 + ox, y0 + orow as f32 * 40.0, widths[i], 32.0);
                let label_w = widths[i] - 42.0;
                let hov = hits.hovered(r);
                glass(d2d, r, 16.0, if hov { 2.0 } else { 1.2 });
                let mono = name_color(&sc.name);
                d2d.fill_circle(r.x + 16.0, r.cy(), 10.0, mono);
                let initial: String = sc
                    .name
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().collect())
                    .unwrap_or_default();
                d2d.draw_text(
                    &initial,
                    r.x + 6.0,
                    r.y,
                    20.0,
                    r.h,
                    ICON_ON_WHITE,
                    &d2d.font_semibold,
                    1,
                );
                d2d.draw_text(
                    &sc.name,
                    r.x + 31.0,
                    r.y,
                    label_w + 6.0,
                    r.h,
                    TEXT_PRIMARY,
                    &d2d.font_small,
                    0,
                );
                hits.push(r, UiAction::LaunchShortcut(i));
                if hov {
                    let xr = Rect::new(r.x + r.w - 12.0, r.y - 4.0, 14.0, 14.0);
                    d2d.fill_circle(xr.cx(), xr.cy(), 7.0, rgba(60, 60, 66, 1.0));
                    draw_icon_x(d2d, xr.cx(), xr.cy(), 2.6, TEXT_PRIMARY);
                    hits.push(xr, UiAction::RemoveShortcut(sc.id));
                }
            }
            let (px, prow) = *pos.last().unwrap_or(&(0.0, 0));
            icon_button(
                d2d,
                hits,
                rb.x + 10.0 + px + 17.0,
                y0 + prow as f32 * 40.0 + 16.0,
                16.0,
                false,
                UiAction::FocusInput(2),
                |d, x, y, c| draw_icon_plus(d, x, y, 5.5, c),
            );
        }
    }

    // Command result floats over the cards, drawn last so it also wins hit-testing.
    if let Some(cmd) = data.command {
        draw_command_row(d2d, cmd, Rect::new(b.x, b.y + 42.0, b.w, 44.0), hits);
    }
}

/// CPU (sky) and RAM (violet) history as thin bars, newest on the right.
fn draw_sparkline(
    d2d: &D2dRenderer,
    hist: &std::collections::VecDeque<(f32, f32)>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) {
    let n = crate::modules::sysstats::HIST_LEN as f32;
    let bw = w / n;
    let off = crate::modules::sysstats::HIST_LEN - hist.len();
    for (i, (cpu, ram)) in hist.iter().enumerate() {
        let bx = x + (off + i) as f32 * bw;
        let rh = (ram.clamp(0.0, 1.0) * h).max(1.0);
        d2d.fill_rect(bx, y + h - rh, bw * 0.7, rh, with_alpha(VIOLET, 0.35));
        let ch = (cpu.clamp(0.0, 1.0) * h).max(1.0);
        d2d.fill_rect(bx, y + h - ch, bw * 0.7, ch, with_alpha(SKY, 0.9));
    }
}

/// The inline answer under the search box: "= 1,056", "Start 20 min timer", "Open Notepad".
fn draw_command_row(d2d: &D2dRenderer, cmd: &Command, r: Rect, hits: &mut UiHitMap) {
    let ready = !cmd.hint.is_empty();
    let col = match cmd.kind {
        CmdKind::Calc | CmdKind::Convert => SKY,
        CmdKind::Timer { .. } => SKY,
        CmdKind::Stopwatch => AMBER,
        CmdKind::Open { .. } | CmdKind::Focus { .. } | CmdKind::PlayPlaylist { .. } | CmdKind::SpotifySearch { .. } | CmdKind::SpotifyDevice { .. } => VIOLET,
        CmdKind::Power(_) => ROSE,
    };
    let hov = ready && hits.hovered(r);
    d2d.fill_round_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        14.0,
        if hov {
            rgba(30, 34, 50, 0.99)
        } else {
            rgba(18, 20, 30, 0.985)
        },
    );
    d2d.draw_round_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        14.0,
        with_alpha(col, if ready { 0.55 } else { 0.25 }),
        1.2,
    );

    let badge = Rect::new(r.x + 10.0, r.cy() - 14.0, 28.0, 28.0);
    d2d.fill_circle(badge.cx(), badge.cy(), 14.0, with_alpha(col, 0.18));
    match cmd.kind {
        CmdKind::Calc | CmdKind::Convert => {
            d2d.draw_text(
                "=",
                badge.x,
                badge.y - 1.0,
                badge.w,
                badge.h,
                col,
                &d2d.font_bold,
                1,
            );
        }
        CmdKind::Timer { .. } => draw_icon_timer_dial(d2d, badge.cx(), badge.cy(), 7.5, col),
        CmdKind::Stopwatch => draw_icon_stopwatch(d2d, badge.cx(), badge.cy(), 7.5, col),
        CmdKind::Open { .. } | CmdKind::Focus { .. } | CmdKind::PlayPlaylist { .. } | CmdKind::SpotifySearch { .. } | CmdKind::SpotifyDevice { .. } => {
            draw_icon_widgets(d2d, badge.cx(), badge.cy(), 7.5, col)
        }
        CmdKind::Power(_) => {
            d2d.draw_arc_ring(badge.cx(), badge.cy(), 6.5, -60.0, 300.0, col, 2.0);
            d2d.fill_rect(badge.cx() - 1.0, badge.cy() - 8.0, 2.0, 8.0, col);
        }
    }

    let title = cmd.title.strip_prefix("= ").unwrap_or(&cmd.title);
    let hint_w = if ready { 96.0 } else { 0.0 };
    d2d.draw_text(
        title,
        r.x + 48.0,
        r.y,
        r.w - 48.0 - hint_w - 14.0,
        r.h,
        if ready { TEXT_PRIMARY } else { TEXT_SECONDARY },
        &d2d.font_bold,
        0,
    );
    if ready {
        d2d.draw_text(
            cmd.hint,
            r.x + r.w - hint_w - 14.0,
            r.y,
            hint_w,
            r.h,
            TEXT_MUTED,
            &d2d.font_tiny,
            2,
        );
        hits.push(r, UiAction::SubmitSearch);
    }
}

fn name_color(seed: &str) -> D2D1_COLOR_F {
    let hash = seed.bytes().fold(5381u32, |h, b| {
        h.wrapping_mul(33)
            .wrapping_add(b.to_ascii_lowercase() as u32)
    });
    [SKY, EMERALD, VIOLET, AMBER, ROSE, WATER_CYAN][(hash % 6) as usize]
}

// ---- Music ---------------------------------------------------------------

thread_local! {
    static COVER_BMPS: std::cell::RefCell<std::collections::HashMap<String, (u32, ID2D1Bitmap)>> = Default::default();
}

fn playlist_cover(d2d: &D2dRenderer, p: &crate::modules::spotify::Playlist) -> Option<ID2D1Bitmap> {
    let gen = d2d.generation.get();
    if let Some(b) = COVER_BMPS.with(|m| {
        m.borrow()
            .get(&p.image)
            .filter(|(g, _)| *g == gen)
            .map(|(_, b)| b.clone())
    }) {
        return Some(b);
    }
    let img = crate::modules::spotify::cover_for(p)?;
    let bmp = d2d.create_bitmap(img.w, img.h, &img.bgra)?;
    COVER_BMPS.with(|m| m.borrow_mut().insert(p.image.clone(), (gen, bmp.clone())));
    Some(bmp)
}

/// Spotify playlists: pinned ones first; click a row to play it, the pin keeps it on top.
fn draw_playlist_drawer(
    d2d: &D2dRenderer,
    data: &ShellData<'_>,
    lr: Rect,
    accent: D2D1_COLOR_F,
    hits: &mut UiHitMap,
) {
    card(d2d, lr);
    let sp = data.spotify;
    // View switch: Playlists | Up next.
    for (k, label) in ["Playlists", "Up next"].iter().enumerate() {
        let r = Rect::new(lr.x + 10.0 + k as f32 * 86.0, lr.y + 6.0, 80.0, 20.0);
        let on = sp.view_queue == (k == 1);
        if on {
            d2d.fill_round_rect(r.x, r.y, r.w, r.h, 10.0, with_alpha(accent, 0.22));
        } else if hits.hovered(r) {
            d2d.fill_round_rect(r.x, r.y, r.w, r.h, 10.0, rgba(255, 255, 255, 0.08));
        }
        d2d.draw_text(label, r.x, r.y, r.w, r.h, if on { accent } else { TEXT_SECONDARY }, &d2d.font_small, 1);
        hits.push(r, UiAction::SpView(k == 1));
    }
    let lr = Rect::new(lr.x, lr.y + 30.0, lr.w, lr.h - 30.0);
    if sp.view_queue {
        if sp.queue.is_empty() {
            let msg = if sp.queue_loaded { "Nothing queued" } else { "Loading queue…" };
            d2d.draw_text(msg, lr.x, lr.y, lr.w, lr.h, TEXT_MUTED, &d2d.font_small, 1);
            return;
        }
        let rh = 26.0;
        let vis = ((lr.h - 6.0) / rh).floor().max(1.0) as usize;
        for (i, q) in sp.queue.iter().take(vis).enumerate() {
            let y = lr.y + 3.0 + i as f32 * rh;
            d2d.draw_text(&format!("{}", i + 1), lr.x + 8.0, y, 18.0, rh, TEXT_MUTED, &d2d.font_small, 1);
            let tw = (lr.w - 40.0) * 0.6;
            let t = fit_text(d2d, &q.title, &d2d.font_small, tw);
            d2d.draw_text(&t, lr.x + 30.0, y, tw, rh, TEXT_PRIMARY, &d2d.font_small, 0);
            let aw = lr.w - 40.0 - tw - 8.0;
            let a = fit_text(d2d, &q.artist, &d2d.font_small, aw);
            d2d.draw_text(&a, lr.x + 30.0 + tw + 8.0, y, aw, rh, TEXT_MUTED, &d2d.font_small, 0);
        }
        return;
    }
    let rows = crate::modules::spotify::playlist_rows(sp);
    if rows.is_empty() {
        let (msg, reconnect) = if sp.scope_missing {
            ("Spotify needs new permissions to list your playlists", true)
        } else if sp.playlists_loaded {
            ("No playlists found", false)
        } else {
            ("Loading playlists…", false)
        };
        d2d.draw_text(
            msg,
            lr.x,
            lr.y + if reconnect { 22.0 } else { 0.0 },
            lr.w,
            if reconnect { 24.0 } else { lr.h },
            TEXT_MUTED,
            &d2d.font_small,
            1,
        );
        if reconnect {
            let r = Rect::new(lr.cx() - 50.0, lr.y + 56.0, 100.0, 26.0);
            d2d.fill_round_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                13.0,
                with_alpha(accent, if hits.hovered(r) { 0.34 } else { 0.2 }),
            );
            d2d.draw_text("Reconnect", r.x, r.y, r.w, r.h, accent, &d2d.font_bold, 1);
            hits.push(r, UiAction::SpotifyConnect);
        }
        return;
    }
    // Grid of covers with the name underneath; scrolls by whole rows.
    let (cols, vis_rows) = (4usize, 2usize);
    let (pad, gap) = (10.0, 6.0);
    let tile_w = (lr.w - pad * 2.0 - gap * (cols as f32 - 1.0)) / cols as f32;
    let tile_h = (lr.h - pad * 2.0 - gap) / vis_rows as f32;
    let total_rows = rows.len().div_ceil(cols);
    let max = total_rows.saturating_sub(vis_rows);
    let first = data.scroll.min(max);
    hits.scroll_area = Some(lr);
    hits.scroll_max = max;
    for (n, (p, pinned)) in rows.iter().enumerate() {
        let (row, col) = (n / cols, n % cols);
        if row < first || row >= first + vis_rows {
            continue;
        }
        let t = Rect::new(
            lr.x + pad + col as f32 * (tile_w + gap),
            lr.y + pad + (row - first) as f32 * (tile_h + gap),
            tile_w,
            tile_h,
        );
        let hov = hits.hovered(t);
        if hov {
            d2d.fill_round_rect(t.x, t.y, t.w, t.h, 12.0, rgba(255, 255, 255, 0.08));
        }
        let cs = (t.h - 24.0).min(t.w - 12.0);
        let cov = Rect::new(t.cx() - cs / 2.0, t.y + 5.0, cs, cs);
        d2d.fill_round_rect(
            cov.x,
            cov.y,
            cov.w,
            cov.h,
            9.0,
            with_alpha(if *pinned { accent } else { TEXT_MUTED }, 0.22),
        );
        match playlist_cover(d2d, p) {
            Some(b) => d2d.draw_bitmap_rounded(&b, cov.x, cov.y, cov.w, cov.h, 9.0, 1.0),
            None => draw_icon_music(
                d2d,
                cov.cx(),
                cov.cy(),
                cs * 0.2,
                with_alpha(TEXT_SECONDARY, 0.8),
            ),
        }
        let now = !sp.context_playlist.is_empty() && p.id == sp.context_playlist;
        if now {
            d2d.draw_round_rect(cov.x, cov.y, cov.w, cov.h, 9.0, accent, 2.0);
            // Playing badge: bottom-left of the cover, animated bars while audio runs.
            d2d.fill_circle(
                cov.x + 14.0,
                cov.y + cov.h - 14.0,
                10.5,
                rgba(0, 0, 0, 0.68),
            );
            draw_spectrum(
                d2d,
                cov.x + 9.0,
                cov.y + cov.h - 14.0,
                3,
                2.4,
                1.8,
                8.0,
                data.anim_t,
                data.media.is_playing,
                accent,
            );
        }
        let name = fit_text(d2d, &p.name, &d2d.font_small, t.w - 8.0);
        d2d.draw_text(
            &name,
            t.x + 4.0,
            cov.y + cov.h + 2.0,
            t.w - 8.0,
            18.0,
            if now {
                accent
            } else if hov {
                TEXT_PRIMARY
            } else {
                TEXT_SECONDARY
            },
            &d2d.font_small,
            1,
        );
        hits.push(t, UiAction::SpPlay(n));
        // Pin badge in the cover's top-right corner (always shown when pinned, else on hover).
        let pin = Rect::new(cov.x + cov.w - 22.0, cov.y + 3.0, 19.0, 19.0);
        if *pinned || hov {
            d2d.fill_circle(pin.cx(), pin.cy(), 9.5, rgba(0, 0, 0, 0.62));
            draw_icon_pin(
                d2d,
                pin.cx(),
                pin.cy(),
                5.0,
                if *pinned {
                    accent
                } else if hits.hovered(pin) {
                    TEXT_PRIMARY
                } else {
                    TEXT_SECONDARY
                },
                *pinned,
            );
        }
        hits.push_priority(pin, UiAction::SpPin(n));
        // "+" badge bottom-right of the cover: add the playing song to this playlist.
        if hov && !sp.track_id.is_empty() {
            let add = Rect::new(cov.x + cov.w - 22.0, cov.y + cov.h - 22.0, 19.0, 19.0);
            let ah = hits.hovered(add);
            d2d.fill_circle(add.cx(), add.cy(), 9.5, if ah { with_alpha(accent, 0.9) } else { rgba(0, 0, 0, 0.62) });
            let c = if ah { TEXT_PRIMARY } else { TEXT_SECONDARY };
            d2d.draw_line(add.cx() - 4.0, add.cy(), add.cx() + 4.0, add.cy(), c, 1.8);
            d2d.draw_line(add.cx(), add.cy() - 4.0, add.cx(), add.cy() + 4.0, c, 1.8);
            hits.push_priority(add, UiAction::SpAdd(n));
        }
    }
}

fn draw_music_tab(d2d: &D2dRenderer, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    let m = data.media;
    if !m.has_session {
        let art = Rect::new(b.cx() - 34.0, b.y + 18.0, 68.0, 68.0);
        draw_art(d2d, data, art, 20.0);
        d2d.draw_text(
            "Nothing playing",
            b.x,
            art.y + art.h + 12.0,
            b.w,
            24.0,
            TEXT_PRIMARY,
            &d2d.font_title,
            1,
        );
        d2d.draw_text(
            "Spotify, browsers, Media Player and most players show up here automatically",
            b.x,
            art.y + art.h + 38.0,
            b.w,
            18.0,
            TEXT_MUTED,
            &d2d.font_small,
            1,
        );
        return;
    }
    let accent = data.accent();
    // Cover + transport block: a fixed 136 DIP tall row; the lyrics drawer hangs below it.
    let art = Rect::new(b.x, b.y, 136.0, 136.0);
    d2d.fill_glow(
        art.cx(),
        art.cy() + 10.0,
        150.0,
        120.0,
        with_alpha(accent, 0.38),
    );
    draw_art(d2d, data, art, 22.0);

    let rx = art.x + art.w + 20.0;
    let rw = b.x + b.w - rx;
    // Source chip (click to switch players)
    let mut src_label = if m.session_count > 1 {
        format!("{}  ·  {} players", m.source_name, m.session_count)
    } else {
        m.source_name.clone()
    };
    if let Some(n) = data
        .sp_ctl
        .then(|| crate::modules::spotify::playing_from(data.spotify))
        .flatten()
    {
        src_label = format!("{}  ·  from {}", src_label, n);
    }
    let chip_cap = if data.sp_ctl { rw - 130.0 } else { rw };
    let src_label = fit_text(d2d, &src_label, &d2d.font_tiny, chip_cap - 34.0);
    let chip_w = d2d.measure_text(&src_label, &d2d.font_tiny) + 34.0;
    let chip = Rect::new(rx, b.y, chip_w.min(chip_cap), 20.0);
    d2d.fill_round_rect(
        chip.x,
        chip.y,
        chip.w,
        chip.h,
        10.0,
        with_alpha(accent, if hits.hovered(chip) { 0.28 } else { 0.16 }),
    );
    d2d.fill_circle(chip.x + 11.0, chip.cy(), 3.0, accent);
    d2d.draw_text(
        &src_label,
        chip.x + 20.0,
        chip.y,
        chip.w - 24.0,
        chip.h,
        accent,
        &d2d.font_tiny,
        0,
    );
    if m.session_count > 1 {
        hits.push(chip, UiAction::MediaCycleSource);
    }

    draw_spectrum(
        d2d,
        rx + rw - 34.0,
        b.y + 10.0,
        6,
        3.0,
        2.6,
        14.0,
        data.anim_t,
        m.is_playing,
        accent,
    );
    if data.sp_ctl {
        let sp = data.spotify;
        let ry = b.y + 10.0;
        let x0 = rx + rw - 34.0 - 8.0 - 11.0;
        icon_button(
            d2d,
            hits,
            x0 - 54.0,
            ry,
            11.0,
            sp.shuffle,
            UiAction::SpShuffle,
            |d, x, y, c| draw_icon_shuffle(d, x, y, 6.0, if sp.shuffle { accent } else { c }),
        );
        icon_button(
            d2d,
            hits,
            x0 - 27.0,
            ry,
            11.0,
            sp.repeat > 0,
            UiAction::SpRepeat,
            |d, x, y, c| {
                draw_icon_repeat(
                    d,
                    x,
                    y,
                    6.0,
                    if sp.repeat > 0 { accent } else { c },
                    sp.repeat == 2,
                )
            },
        );
        let liked = sp.liked == Some(true);
        icon_button(
            d2d,
            hits,
            x0,
            ry,
            11.0,
            liked,
            UiAction::SpLike,
            |d, x, y, c| draw_icon_heart(d, x, y, 5.6, if liked { ROSE } else { c }, liked),
        );
    }
    let title = if m.title.is_empty() {
        "Unknown title"
    } else {
        &m.title
    };
    draw_swap_text(
        d2d,
        data,
        title,
        data.prev_title,
        rx,
        b.y + 24.0,
        rw,
        26.0,
        TEXT_PRIMARY,
        &d2d.font_title,
        0,
    );
    let join = |artist: &str, album: &str| match (artist.is_empty(), album.is_empty()) {
        (false, false) => format!("{artist}  —  {album}"),
        (false, true) => artist.to_string(),
        (true, false) => album.to_string(),
        _ => String::new(),
    };
    let sub = join(&m.artist, &m.album);
    draw_swap_text(
        d2d,
        data,
        &sub,
        data.prev_artist,
        rx,
        b.y + 50.0,
        rw,
        18.0,
        TEXT_SECONDARY,
        &d2d.font_small,
        0,
    );

    // Scrubber
    let pos = m.live_position_secs();
    let dur = m.duration_secs;
    let sy = b.y + 74.0;
    if dur > 0.0 {
        let ratio = data.seek_preview.unwrap_or((pos / dur) as f32);
        slider_thin(
            d2d,
            hits,
            Rect::new(rx, sy, rw, 10.0),
            ratio,
            accent,
            SLIDER_SEEK,
            0,
        );
        let shown = ratio as f64 * dur;
        d2d.draw_text(
            &fmt_duration(shown),
            rx,
            sy + 9.0,
            60.0,
            14.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            0,
        );
        d2d.draw_text(
            &format!("-{}", fmt_duration(dur - shown)),
            rx + rw - 60.0,
            sy + 9.0,
            60.0,
            14.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            2,
        );
    } else {
        d2d.draw_text(
            "Live",
            rx,
            sy - 3.0,
            60.0,
            16.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            0,
        );
    }

    // Transport
    let cy = b.y + 118.0;
    let mid = rx + rw * 0.5;
    icon_button(
        d2d,
        hits,
        mid - 50.0,
        cy,
        15.0,
        false,
        UiAction::MediaPrev,
        |d, x, y, c| draw_icon_prev(d, x, y, 6.0, c),
    );
    let play = Rect::new(mid - 18.0, cy - 18.0, 36.0, 36.0);
    d2d.fill_circle(
        play.cx(),
        play.cy(),
        18.0,
        if hits.hovered(play) {
            rgba(255, 255, 255, 1.0)
        } else {
            PILL_WHITE
        },
    );
    if m.is_playing {
        draw_icon_pause(d2d, play.cx(), play.cy(), 7.0, ICON_ON_WHITE);
    } else {
        draw_icon_play(d2d, play.cx() + 1.5, play.cy(), 7.0, ICON_ON_WHITE);
    }
    hits.push(play, UiAction::MediaTogglePlay);
    icon_button(
        d2d,
        hits,
        mid + 50.0,
        cy,
        15.0,
        false,
        UiAction::MediaNext,
        |d, x, y, c| draw_icon_next(d, x, y, 6.0, c),
    );
    // The playing app's own volume (Spotify's slider), separate from the PC volume.
    match data.src_vol {
        Some((v, muted)) => {
            let shown = if muted { 0.0 } else { v };
            let ir = Rect::new(rx, cy - 13.0, 26.0, 26.0);
            let hov = hits.hovered(ir);
            glass(d2d, ir, 13.0, if hov { 2.0 } else { 1.1 });
            draw_icon_speaker(
                d2d,
                ir.cx(),
                ir.cy(),
                6.2,
                if muted {
                    ROSE
                } else if hov {
                    TEXT_PRIMARY
                } else {
                    TEXT_SECONDARY
                },
                muted,
            );
            hits.push(ir, UiAction::ToggleSourceMute);
            slider_thin(
                d2d,
                hits,
                Rect::new(rx + 36.0, cy - 5.0, 74.0, 10.0),
                shown,
                accent,
                SLIDER_SRC,
                0,
            );
            d2d.draw_text(
                &format!("{}", (shown * 100.0).round() as i32),
                rx + 116.0,
                cy - 8.0,
                28.0,
                16.0,
                TEXT_MUTED,
                &d2d.font_tiny,
                0,
            );
        }
        None => {
            let ir = Rect::new(rx, cy - 13.0, 26.0, 26.0);
            glass(d2d, ir, 13.0, 0.6);
            draw_icon_speaker(d2d, ir.cx(), ir.cy(), 6.2, TEXT_MUTED, false);
        }
    }
    if data.sp_ctl {
        icon_button(
            d2d,
            hits,
            rx + rw - 15.0 - 34.0,
            cy,
            15.0,
            data.show_lists,
            UiAction::SpLists,
            |d, x, y, c| draw_icon_playlist(d, x, y, 6.0, c),
        );
    }
    // Lyrics toggle: lyrics stay hidden until asked for.
    icon_button(
        d2d,
        hits,
        rx + rw - 15.0,
        cy,
        15.0,
        data.show_lyrics && !data.show_lists,
        UiAction::MediaToggleLyrics,
        |d, x, y, c| draw_icon_lyrics(d, x, y, 6.0, c),
    );

    if data.sp_ctl && data.show_lists {
        draw_playlist_drawer(
            d2d,
            data,
            Rect::new(b.x, art.y + art.h + 10.0, b.w, LISTS_DRAWER_H),
            accent,
            hits,
        );
        return;
    }
    if !data.show_lyrics {
        return;
    }

    // Lyrics drawer: three lines, the sung one centred and sliding up as the song moves on.
    let lr = Rect::new(b.x, art.y + art.h + 10.0, b.w, LYRICS_DRAWER_H);
    card(d2d, lr);
    const ROW: f32 = 31.0;
    // Timing nudge: if the words show up late/early, shift them in 0.1 s steps.
    {
        let lead = crate::modules::lyrics::lyric_lead();
        let y = lr.y + lr.h - 20.0;
        let minus = Rect::new(lr.x + lr.w - 118.0, y, 20.0, 16.0);
        let plus = Rect::new(lr.x + lr.w - 26.0, y, 20.0, 16.0);
        for (r, lbl, a) in [
            (minus, "−", UiAction::LyricSync(-100)),
            (plus, "+", UiAction::LyricSync(100)),
        ] {
            d2d.fill_round_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                8.0,
                rgba(255, 255, 255, if hits.hovered(r) { 0.16 } else { 0.07 }),
            );
            d2d.draw_text(lbl, r.x, r.y, r.w, r.h, TEXT_SECONDARY, &d2d.font_tiny, 1);
            hits.push_priority(r, a);
        }
        d2d.draw_text(
            &format!("Sync {:+.1}s", lead),
            minus.x + 22.0,
            y,
            68.0,
            16.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            1,
        );
        let nx = Rect::new(lr.x + 8.0, y, 74.0, 16.0);
        d2d.fill_round_rect(
            nx.x,
            nx.y,
            nx.w,
            nx.h,
            8.0,
            rgba(255, 255, 255, if hits.hovered(nx) { 0.16 } else { 0.07 }),
        );
        d2d.draw_text(
            "Other version",
            nx.x,
            nx.y,
            nx.w,
            nx.h,
            TEXT_SECONDARY,
            &d2d.font_tiny,
            1,
        );
        hits.push_priority(nx, UiAction::LyricNext);
    }
    if !data.lyrics.synced.is_empty() {
        let lines = &data.lyrics.synced;
        let Some(active) = active_line_index(lines, pos) else {
            // Song intro: nothing is sung yet, so don't reveal the first line early.
            let beat = ((data.anim_t * 1.6).sin() * 0.5 + 0.5) * 0.4 + 0.35;
            d2d.draw_text(
                "♪",
                lr.x,
                lr.y,
                lr.w,
                lr.h,
                with_alpha(data.accent_text(0.55), beat),
                &d2d.font_title,
                1,
            );
            return;
        };
        // 0 right after the line changes, 1 once it has slid into place.
        let slide = ease_out(
            ((pos + crate::modules::lyrics::lyric_lead() - lines[active].time_secs) / 0.38) as f32,
        );
        let centre = active as f32 - (1.0 - slide);
        let lo = active.saturating_sub(2);
        d2d.push_clip(lr.x, lr.y + 4.0, lr.w, lr.h - 8.0);
        for i in lo..(active + 3).min(lines.len()) {
            let dist = (i as f32 - centre).abs();
            if dist > 1.6 {
                continue;
            }
            let ry = lr.y + (lr.h - ROW) * 0.5 + (i as f32 - centre) * ROW;
            let rr = Rect::new(lr.x + 16.0, ry, lr.w - 32.0, ROW);
            let focus = (1.0 - dist).clamp(0.0, 1.0);
            let fade = (1.6 - dist).clamp(0.0, 1.0).min(1.0);
            let hov = hits.hovered(rr) && dist > 0.5;
            let lit_col = data.accent_text(0.55);
            let raw = if lines[i].text.is_empty() {
                "♪"
            } else {
                lines[i].text.as_str()
            };
            let row_font = if i == active && focus > 0.5 && !lines[i].text.is_empty() {
                d2d.lyric_font()
            } else if focus > 0.5 {
                &d2d.font_bold
            } else {
                &d2d.font_small
            };
            let fitted = fit_text(d2d, raw, row_font, rr.w - 4.0);
            let text = fitted.as_str();
            if i == active && focus > 0.5 && !lines[i].text.is_empty() {
                // Karaoke on the sung line.
                let span = lines
                    .get(i + 1)
                    .map(|l| l.time_secs - lines[i].time_secs)
                    .unwrap_or(5.0);
                let px = karaoke_px(
                    d2d,
                    text,
                    d2d.lyric_font(),
                    pos + crate::modules::lyrics::lyric_lead() - lines[i].time_secs,
                    span,
                );
                d2d.draw_text(
                    text,
                    rr.x,
                    rr.y,
                    rr.w,
                    rr.h,
                    with_alpha(mix(TEXT_MUTED, lit_col, 0.35), fade),
                    d2d.lyric_font(),
                    1,
                );
                let tw0 = d2d.measure_text(text, d2d.lyric_font());
                let left = rr.x + (rr.w - tw0) * 0.5;
                d2d.push_clip(left - 2.0, rr.y, px + 2.0, rr.h);
                d2d.draw_text(
                    text,
                    rr.x,
                    rr.y,
                    rr.w,
                    rr.h,
                    with_alpha(lit_col, fade),
                    d2d.lyric_font(),
                    1,
                );
                d2d.pop_clip();
            } else {
                let col = mix(
                    if hov { TEXT_SECONDARY } else { TEXT_MUTED },
                    lit_col,
                    focus,
                );
                d2d.draw_text(
                    text,
                    rr.x,
                    rr.y,
                    rr.w,
                    rr.h,
                    with_alpha(col, col.a * fade),
                    if focus > 0.5 {
                        &d2d.font_bold
                    } else {
                        &d2d.font_small
                    },
                    1,
                );
            }
            hits.push(
                rr,
                UiAction::SeekLyric((lines[i].time_secs * 1000.0) as u32),
            );
        }
        d2d.pop_clip();
    } else if !data.lyrics.plain.is_empty() {
        let rows = 3usize;
        for (row, line) in data
            .lyrics
            .plain
            .iter()
            .skip(data.scroll)
            .take(rows)
            .enumerate()
        {
            d2d.draw_text(
                line,
                lr.x + 16.0,
                lr.y + 7.0 + row as f32 * ROW,
                lr.w - 32.0,
                ROW,
                TEXT_SECONDARY,
                &d2d.font_small,
                1,
            );
        }
        hits.scroll_area = Some(lr);
        hits.scroll_max = data.lyrics.plain.len().saturating_sub(rows);
    } else {
        let msg = if data.lyrics.loading {
            "Looking for lyrics…"
        } else {
            "No lyrics for this track"
        };
        d2d.draw_text(msg, lr.x, lr.y, lr.w, lr.h, TEXT_MUTED, &d2d.font_small, 1);
    }
}

// ---- Tasks ---------------------------------------------------------------

fn draw_tasks_tab(d2d: &D2dRenderer, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    let filters = [
        TaskFilter::Today,
        TaskFilter::Upcoming,
        TaskFilter::Completed,
    ];
    let active = filters
        .iter()
        .position(|f| *f == data.task_filter)
        .unwrap_or(0);
    segmented(
        d2d,
        hits,
        Rect::new(b.x, b.y, 260.0, 28.0),
        &["All open", "Upcoming", "Done"],
        active,
        |i| UiAction::SetTaskFilter(filters[i]),
    );
    if data.task_filter == TaskFilter::Completed && !data.tasks.is_empty() {
        button(
            d2d,
            hits,
            Rect::new(b.x + b.w - 100.0, b.y, 100.0, 28.0),
            "Clear done",
            Btn::Tinted(ROSE),
            UiAction::ClearCompletedTasks,
        );
    } else {
        let total = data.open_tasks + data.done_tasks;
        let txt = if total == 0 {
            String::new()
        } else {
            format!("{} of {} done", data.done_tasks, total)
        };
        d2d.draw_text(
            &txt,
            b.x + b.w - 160.0,
            b.y,
            160.0,
            28.0,
            TEXT_MUTED,
            &d2d.font_small,
            2,
        );
    }

    let ir = Rect::new(b.x, b.y + 38.0, b.w - 40.0, 32.0);
    text_input(
        d2d,
        hits,
        ir,
        data.task_input,
        "Add a task — try “Call Alex 15:30” or “Stretch in 20m”",
        data.focused_input == Some(1),
        1,
        14.0,
    );
    let add = Rect::new(b.x + b.w - 32.0, ir.y, 32.0, 32.0);
    d2d.fill_circle(
        add.cx(),
        add.cy(),
        16.0,
        if hits.hovered(add) {
            rgba(255, 255, 255, 1.0)
        } else {
            PILL_WHITE
        },
    );
    draw_icon_plus(d2d, add.cx(), add.cy(), 5.5, ICON_ON_WHITE);
    hits.push(add, UiAction::AddTask);

    let list = Rect::new(b.x, ir.y + 42.0, b.w, b.y + b.h - (ir.y + 42.0));
    let row_h = 34.0;
    let rows = (list.h / row_h).floor().max(1.0) as usize;
    hits.scroll_area = Some(list);
    hits.scroll_max = data.tasks.len().saturating_sub(rows);
    if data.tasks.is_empty() {
        let msg = match data.task_filter {
            TaskFilter::Today => "All clear. Add something above.",
            TaskFilter::Upcoming => "No timed tasks coming up",
            TaskFilter::Completed => "Nothing completed yet",
        };
        d2d.draw_text(
            msg,
            list.x,
            list.y + 20.0,
            list.w,
            22.0,
            TEXT_MUTED,
            &d2d.font_small,
            1,
        );
        return;
    }
    let start = data.scroll.min(hits.scroll_max);
    for (i, t) in data.tasks.iter().skip(start).take(rows).enumerate() {
        let row = Rect::new(list.x, list.y + i as f32 * row_h, list.w, row_h - 4.0);
        let hov = hits.hovered(row);
        d2d.fill_round_rect(
            row.x,
            row.y,
            row.w,
            row.h,
            12.0,
            if hov { CARD_BG_HOVER } else { CARD_BG },
        );
        let cbx = row.x + 18.0;
        let pop = data.task_pop.filter(|(id, _)| *id == t.id).map(|(_, p)| p);
        if let Some(p) = pop {
            // Expanding ring that fades out around the checkbox.
            let e = 1.0 - (1.0 - p) * (1.0 - p);
            let mut c = EMERALD;
            c.a = 0.7 * (1.0 - p);
            d2d.draw_circle(cbx, row.cy(), 8.0 + 10.0 * e, c, 1.6);
        }
        if t.done || pop.is_some() {
            // Overshoot scale: 0.6 -> 1.25 -> 1.
            let s = pop
                .map(|p| {
                    if p < 0.5 {
                        0.6 + 1.3 * p
                    } else {
                        1.25 - 0.5 * (p - 0.5)
                    }
                })
                .unwrap_or(1.0);
            d2d.fill_circle(cbx, row.cy(), 8.0 * s, EMERALD);
            draw_icon_check(d2d, cbx, row.cy(), 4.5 * s, ICON_ON_WHITE);
        } else {
            d2d.draw_circle(
                cbx,
                row.cy(),
                7.5,
                if hov { TEXT_SECONDARY } else { TEXT_MUTED },
                1.4,
            );
        }
        let label_w = row.w - 34.0 - 120.0;
        d2d.draw_text(
            &t.title,
            row.x + 34.0,
            row.y,
            label_w,
            row.h,
            if t.done { TEXT_MUTED } else { TEXT_PRIMARY },
            &d2d.font_small,
            0,
        );
        if t.done {
            let tw = d2d.measure_text(&t.title, &d2d.font_small).min(label_w);
            d2d.fill_rect(row.x + 34.0, row.cy(), tw, 1.0, TEXT_MUTED);
        }
        if !t.due_label.is_empty() {
            let overdue = !t.done && t.reminder_fired;
            d2d.draw_text(
                &t.due_text(),
                row.x + row.w - 120.0,
                row.y,
                80.0,
                row.h,
                if overdue { ROSE } else { SKY },
                &d2d.font_small,
                2,
            );
        }
        hits.push(
            Rect::new(row.x, row.y, row.w - 36.0, row.h),
            UiAction::ToggleTask(t.id),
        );
        let del = Rect::new(row.x + row.w - 32.0, row.y + 3.0, 24.0, row.h - 6.0);
        if hov {
            draw_icon_trash(
                d2d,
                del.cx(),
                del.cy(),
                5.5,
                if hits.hovered(del) { ROSE } else { TEXT_MUTED },
            );
        }
        hits.push(del, UiAction::DeleteTask(t.id));
    }
    if hits.scroll_max > 0 {
        let more = data.tasks.len() - start - rows.min(data.tasks.len() - start);
        if more > 0 {
            d2d.draw_text(
                &format!("+{more} more — scroll"),
                list.x,
                list.y + list.h - 12.0,
                list.w,
                12.0,
                TEXT_MUTED,
                &d2d.font_tiny,
                1,
            );
        }
    }
}

// ---- Focus timer -----------------------------------------------------------

fn draw_timer_tab(d2d: &D2dRenderer, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    let left = Rect::new(b.x, b.y, 230.0, b.h);
    let rx = left.x + left.w + 18.0;
    let rw = b.x + b.w - rx;
    let labels: Vec<&str> = FocusMode::ALL.iter().map(|m| m.label()).collect();
    let active = FocusMode::ALL
        .iter()
        .position(|m| *m == data.focus_mode)
        .unwrap_or(0);
    segmented(
        d2d,
        hits,
        Rect::new(rx, b.y, rw, 28.0),
        &labels,
        active,
        |i| UiAction::SetFocusMode(FocusMode::ALL[i]),
    );
    let body = Rect::new(rx, b.y + 40.0, rw, b.h - 40.0);
    match data.focus_mode {
        FocusMode::Pomodoro => draw_countdown(d2d, data.timer, false, left, body, hits),
        FocusMode::Timer => draw_countdown(d2d, data.quick, true, left, body, hits),
        FocusMode::Stopwatch => draw_stopwatch(d2d, data.stopwatch, left, body, hits),
    }
}

/// Big progress ring in the left card; shared by the countdown and stopwatch modes.
fn draw_ring_card(
    d2d: &D2dRenderer,
    left: Rect,
    frac: f32,
    col: D2D1_COLOR_F,
    dot: bool,
) -> (f32, f32, f32) {
    card_tinted(d2d, left, col, 0.16);
    let rc = (left.cx(), left.cy());
    let rad = (left.h * 0.5 - 22.0).min(96.0);
    d2d.draw_circle(rc.0, rc.1, rad, rgba(255, 255, 255, 0.08), 8.0);
    d2d.draw_arc_ring(rc.0, rc.1, rad, -90.0, frac * 360.0, col, 8.0);
    if dot {
        let a = (-90.0 + frac * 360.0f32).to_radians();
        d2d.fill_circle(rc.0 + rad * a.cos(), rc.1 + rad * a.sin(), 6.0, PILL_WHITE);
    }
    (rc.0, rc.1, rad)
}

/// Pomodoro (`quick == false`) and the one-shot timer (`quick == true`).
fn draw_countdown(
    d2d: &D2dRenderer,
    t: &TimerState,
    quick: bool,
    left: Rect,
    body: Rect,
    hits: &mut UiHitMap,
) {
    let col = if t.is_break {
        EMERALD
    } else if quick {
        VIOLET
    } else {
        SKY
    };
    let (cx, cy, rad) = draw_ring_card(d2d, left, 1.0 - t.progress(), col, t.running);
    d2d.draw_text(
        &t.formatted_remaining(),
        cx - rad,
        cy - 24.0,
        rad * 2.0,
        40.0,
        TEXT_PRIMARY,
        &d2d.font_hero,
        1,
    );
    d2d.draw_text(
        &t.label,
        cx - rad,
        cy + 16.0,
        rad * 2.0,
        18.0,
        col,
        &d2d.font_semibold,
        1,
    );

    let (rx, rw) = (body.x, body.w);
    let state = if t.running {
        "In progress"
    } else if t.remaining_secs < t.total_secs as f64 {
        "Paused"
    } else {
        "Ready"
    };
    d2d.draw_text(
        state,
        rx,
        body.y,
        rw,
        22.0,
        TEXT_PRIMARY,
        &d2d.font_title,
        0,
    );
    let sub = if t.running {
        format!("Ends at {}", t.until_done_clock())
    } else {
        format!("Would end at {}", t.until_done_clock())
    };
    d2d.draw_text(
        &sub,
        rx,
        body.y + 24.0,
        rw,
        18.0,
        TEXT_SECONDARY,
        &d2d.font_small,
        0,
    );

    // Pomodoro shows its round pips; the one-shot timer has none, so everything moves up.
    let mut by = body.y + 48.0;
    if !quick {
        for i in 0..t.total_rounds.min(8) {
            let filled = i + 1 < t.round || (i + 1 == t.round && t.is_break);
            let current = i + 1 == t.round && !t.is_break;
            d2d.fill_round_rect(
                rx + i as f32 * 22.0,
                by + 4.0,
                16.0,
                6.0,
                3.0,
                if filled {
                    col
                } else if current {
                    with_alpha(col, 0.45)
                } else {
                    TRACK_BG
                },
            );
        }
        d2d.draw_text(
            &format!("Round {} of {}", t.round, t.total_rounds),
            rx + t.total_rounds.min(8) as f32 * 22.0 + 6.0,
            by - 3.0,
            120.0,
            20.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            0,
        );
        by += 22.0;
    }

    let step = if quick { 1 } else { 5 };
    button(
        d2d,
        hits,
        Rect::new(rx, by, 120.0, 36.0),
        if t.running { "Pause" } else { "Start" },
        Btn::Primary,
        UiAction::TimerToggle,
    );
    button(
        d2d,
        hits,
        Rect::new(rx + 128.0, by, 84.0, 36.0),
        "Reset",
        Btn::Secondary,
        UiAction::TimerReset,
    );
    button(
        d2d,
        hits,
        Rect::new(rx + 220.0, by, 52.0, 36.0),
        &format!("−{step}"),
        Btn::Secondary,
        UiAction::TimerAdjust(-step),
    );
    button(
        d2d,
        hits,
        Rect::new(rx + 280.0, by, 52.0, 36.0),
        &format!("+{step}"),
        Btn::Secondary,
        UiAction::TimerAdjust(step),
    );

    d2d.draw_text(
        if quick { "Start a timer" } else { "Presets" },
        rx,
        by + 46.0,
        rw,
        18.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    let py = by + 66.0;
    if quick {
        let presets: [(&str, u64); 6] = [
            ("1m", 60),
            ("5m", 300),
            ("10m", 600),
            ("15m", 900),
            ("30m", 1800),
            ("1h", 3600),
        ];
        let gap = 6.0;
        let pw = (rw - gap * 5.0) / 6.0;
        for (i, (lbl, secs)) in presets.iter().enumerate() {
            let r = Rect::new(rx + i as f32 * (pw + gap), py, pw, 32.0);
            let is_cur = t.total_secs == *secs;
            button(
                d2d,
                hits,
                r,
                lbl,
                if is_cur {
                    Btn::Tinted(VIOLET)
                } else {
                    Btn::Secondary
                },
                UiAction::QuickTimer(*secs),
            );
        }
    } else {
        let presets: [(&str, u64, bool); 4] = [
            ("Focus 25", 1500, false),
            ("Deep 50", 3000, false),
            ("Break 5", 300, true),
            ("Long 15", 900, true),
        ];
        let pw = (rw - 3.0 * 8.0) / 4.0;
        for (i, (lbl, secs, brk)) in presets.iter().enumerate() {
            let r = Rect::new(rx + i as f32 * (pw + 8.0), py, pw, 32.0);
            let is_cur = t.total_secs == *secs && t.is_break == *brk;
            button(
                d2d,
                hits,
                r,
                lbl,
                if is_cur {
                    Btn::Tinted(if *brk { EMERALD } else { SKY })
                } else {
                    Btn::Secondary
                },
                UiAction::TimerPreset(*secs, *brk),
            );
        }
    }
}

fn draw_stopwatch(d2d: &D2dRenderer, sw: &Stopwatch, left: Rect, body: Rect, hits: &mut UiHitMap) {
    let el = sw.elapsed();
    // One lap of the ring per minute.
    let sweep = (el.as_secs_f32() % 60.0) / 60.0;
    let (cx, cy, rad) = draw_ring_card(
        d2d,
        left,
        if sw.is_idle() { 0.0 } else { sweep.max(0.004) },
        AMBER,
        sw.running,
    );
    d2d.draw_text(
        &format_clock(el),
        cx - rad,
        cy - 24.0,
        rad * 2.0,
        40.0,
        TEXT_PRIMARY,
        &d2d.font_hero,
        1,
    );
    d2d.draw_text(
        &format_centis(el),
        cx - rad,
        cy + 16.0,
        rad * 2.0,
        18.0,
        AMBER,
        &d2d.font_semibold,
        1,
    );

    let (rx, rw) = (body.x, body.w);
    let state = if sw.running {
        "Running"
    } else if sw.is_idle() {
        "Ready"
    } else {
        "Paused"
    };
    d2d.draw_text(
        state,
        rx,
        body.y,
        rw,
        22.0,
        TEXT_PRIMARY,
        &d2d.font_title,
        0,
    );
    let sub = match sw.laps.len() {
        0 => "Press Lap to mark a split".to_string(),
        1 => "1 lap".to_string(),
        n => format!("{n} laps"),
    };
    d2d.draw_text(
        &sub,
        rx,
        body.y + 24.0,
        rw,
        18.0,
        TEXT_SECONDARY,
        &d2d.font_small,
        0,
    );

    let by = body.y + 48.0;
    button(
        d2d,
        hits,
        Rect::new(rx, by, 120.0, 36.0),
        if sw.running { "Pause" } else { "Start" },
        Btn::Primary,
        UiAction::StopwatchToggle,
    );
    button(
        d2d,
        hits,
        Rect::new(rx + 128.0, by, 84.0, 36.0),
        "Lap",
        if sw.running {
            Btn::Secondary
        } else {
            Btn::Tinted(TEXT_MUTED)
        },
        UiAction::StopwatchLap,
    );
    button(
        d2d,
        hits,
        Rect::new(rx + 220.0, by, 84.0, 36.0),
        "Reset",
        Btn::Secondary,
        UiAction::StopwatchReset,
    );

    // Newest laps first; the fastest and slowest splits get a colour once there are enough to compare.
    let rows = sw.lap_rows();
    let ly = by + 48.0;
    if rows.is_empty() {
        d2d.draw_text(
            "Laps show up here",
            rx,
            ly + 4.0,
            rw,
            18.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            0,
        );
        return;
    }
    let (best, worst) = if rows.len() >= 3 {
        let splits = rows.iter().map(|r| r.1);
        (splits.clone().min(), splits.max())
    } else {
        (None, None)
    };
    for (i, (n, split, total)) in rows.iter().take(4).enumerate() {
        let r = Rect::new(rx, ly + i as f32 * 24.0, rw, 22.0);
        d2d.fill_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            8.0,
            if i % 2 == 0 {
                rgba(255, 255, 255, 0.04)
            } else {
                rgba(255, 255, 255, 0.0)
            },
        );
        let c = if Some(*split) == best {
            EMERALD
        } else if Some(*split) == worst {
            ROSE
        } else {
            TEXT_PRIMARY
        };
        d2d.draw_text(
            &format!("Lap {n}"),
            r.x + 10.0,
            r.y,
            60.0,
            r.h,
            TEXT_MUTED,
            &d2d.font_small,
            0,
        );
        d2d.draw_text(
            &format!("{}{}", format_clock(*split), format_centis(*split)),
            r.x + 70.0,
            r.y,
            100.0,
            r.h,
            c,
            &d2d.font_semibold,
            0,
        );
        d2d.draw_text(
            &format_clock(*total),
            r.x + r.w - 110.0,
            r.y,
            100.0,
            r.h,
            TEXT_SECONDARY,
            &d2d.font_small,
            2,
        );
    }
}

// ---- Water -----------------------------------------------------------------

fn draw_water_tab(d2d: &D2dRenderer, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    let wtr = data.water;
    let left = Rect::new(b.x, b.y, 240.0, b.h);
    card_tinted(d2d, left, WATER_CYAN, 0.16);
    let ratio = (wtr.taken_ml as f32 / wtr.goal_ml.max(1) as f32).clamp(0.0, 1.0);

    // Glass with animated water surface
    let gw = 64.0;
    let gh = left.h - 50.0;
    let gx = left.x + 22.0;
    let gy = left.y + 25.0;
    d2d.fill_round_rect(gx, gy, gw, gh, 16.0, rgba(255, 255, 255, 0.06));
    let fill_h = (gh - 6.0) * ratio;
    if fill_h > 1.0 {
        d2d.push_clip(gx + 3.0, gy + gh - 3.0 - fill_h, gw - 6.0, fill_h);
        d2d.fill_round_rect(gx + 3.0, gy + 3.0, gw - 6.0, gh - 6.0, 13.0, WATER_CYAN);
        // Wave highlight
        let wy = gy + gh - 3.0 - fill_h;
        for i in 0..8 {
            let fx = gx + 3.0 + i as f32 * (gw - 6.0) / 8.0;
            let amp = (data.anim_t * 2.0 + i as f32 * 0.9).sin() * 1.5;
            d2d.fill_circle(fx + 3.5, wy + 1.5 + amp, 4.5, rgba(186, 230, 253, 0.9));
        }
        d2d.pop_clip();
    }
    d2d.draw_round_rect(gx, gy, gw, gh, 16.0, rgba(255, 255, 255, 0.18), 1.2);

    let mx = gx + gw + 18.0;
    let mw = left.x + left.w - mx - 12.0;
    d2d.draw_text(
        "Today",
        mx,
        left.y + 26.0,
        mw,
        18.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    d2d.draw_text(
        &format!("{:.2} L", wtr.taken_ml as f32 / 1000.0),
        mx,
        left.y + 42.0,
        mw,
        40.0,
        WATER_CYAN,
        &d2d.font_hero,
        0,
    );
    d2d.draw_text(
        &format!("of {:.1} L goal", wtr.goal_ml as f32 / 1000.0),
        mx,
        left.y + 82.0,
        mw,
        18.0,
        TEXT_SECONDARY,
        &d2d.font_small,
        0,
    );
    d2d.draw_text(
        &format!("{:.0}%", ratio * 100.0),
        mx,
        left.y + 108.0,
        mw,
        24.0,
        if ratio >= 1.0 { EMERALD } else { TEXT_PRIMARY },
        &d2d.font_title,
        0,
    );
    if ratio >= 1.0 {
        d2d.draw_text(
            "Goal reached",
            mx,
            left.y + 132.0,
            mw,
            18.0,
            EMERALD,
            &d2d.font_small,
            0,
        );
    }

    let rx = left.x + left.w + 12.0;
    let rw = b.x + b.w - rx;
    let right = Rect::new(rx, b.y, rw, b.h);
    card(d2d, right);
    d2d.draw_text(
        "Log a drink",
        rx + 16.0,
        b.y + 12.0,
        rw - 32.0,
        20.0,
        TEXT_PRIMARY,
        &d2d.font_bold,
        0,
    );
    d2d.draw_text(
        &format!(
            "Reminders hourly, {:02}:00 – {:02}:00",
            wtr.start_hour, wtr.end_hour
        ),
        rx + 16.0,
        b.y + 32.0,
        rw - 32.0,
        16.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );

    let bw = (rw - 32.0 - 16.0) / 3.0;
    let by0 = b.y + 58.0;
    let amounts = [
        (150u32, "Sip"),
        (250u32, "Glass"),
        (wtr.bottle_ml, "Bottle"),
    ];
    for (i, (ml, name)) in amounts.iter().enumerate() {
        let r = Rect::new(rx + 16.0 + i as f32 * (bw + 8.0), by0, bw, 56.0);
        let hov = hits.hovered(r);
        d2d.fill_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            14.0,
            with_alpha(WATER_CYAN, if hov { 0.26 } else { 0.14 }),
        );
        d2d.draw_text(
            &format!("+{ml}"),
            r.x,
            r.y + 8.0,
            r.w,
            22.0,
            WATER_CYAN,
            &d2d.font_title,
            1,
        );
        d2d.draw_text(
            &format!("ml · {name}"),
            r.x,
            r.y + 30.0,
            r.w,
            16.0,
            TEXT_SECONDARY,
            &d2d.font_tiny,
            1,
        );
        hits.push(r, UiAction::WaterAdd(*ml));
    }
    let by1 = by0 + 66.0;
    let sw = (rw - 32.0 - 16.0) / 3.0;
    button(
        d2d,
        hits,
        Rect::new(rx + 16.0, by1, sw, 30.0),
        "Undo 250",
        Btn::Secondary,
        UiAction::WaterUndo,
    );
    button(
        d2d,
        hits,
        Rect::new(rx + 24.0 + sw, by1, sw, 30.0),
        "Snooze 30m",
        Btn::Secondary,
        UiAction::WaterSnooze(30),
    );
    button(
        d2d,
        hits,
        Rect::new(rx + 32.0 + sw * 2.0, by1, sw, 30.0),
        "Reset day",
        Btn::Secondary,
        UiAction::WaterResetDay,
    );
    d2d.draw_text(
        "Daily goal",
        rx + 16.0,
        by1 + 40.0,
        90.0,
        26.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    let goals = [1500u32, 2000, 2500, 3000];
    let gi = goals
        .iter()
        .position(|g| *g == wtr.goal_ml)
        .unwrap_or(usize::MAX);
    segmented(
        d2d,
        hits,
        Rect::new(rx + 90.0, by1 + 40.0, rw - 106.0, 26.0),
        &["1.5 L", "2 L", "2.5 L", "3 L"],
        gi,
        |i| UiAction::SetWaterGoal(goals[i]),
    );
}

// ---- Shelf + clipboard --------------------------------------------------------

fn draw_shelf_tab(d2d: &D2dRenderer, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    let gap = 10.0;
    let left = Rect::new(b.x, b.y, (b.w - gap) * 0.5, b.h);
    let right = Rect::new(left.x + left.w + gap, b.y, left.w, b.h);

    card(d2d, left);
    d2d.draw_text(
        "Files",
        left.x + 14.0,
        left.y + 8.0,
        100.0,
        20.0,
        TEXT_PRIMARY,
        &d2d.font_bold,
        0,
    );
    if !data.shelf.is_empty() {
        button(
            d2d,
            hits,
            Rect::new(left.x + left.w - 66.0, left.y + 8.0, 54.0, 22.0),
            "Clear",
            Btn::Secondary,
            UiAction::ClearShelf,
        );
    }
    let lr = Rect::new(left.x + 8.0, left.y + 38.0, left.w - 16.0, left.h - 46.0);
    if data.shelf.is_empty() || data.drag_active {
        // Drop zone (lit up while files are being dragged over the island)
        let dz = Rect::new(lr.x + 4.0, lr.y, lr.w - 8.0, lr.h - 4.0);
        let (fill, edge, icon, line1) = if data.drag_active {
            let pulse = 0.5 + 0.5 * (data.anim_t * 4.0).sin();
            (
                with_alpha(SKY, 0.10 + 0.05 * pulse),
                with_alpha(SKY, 0.75),
                SKY,
                "Release to add",
            )
        } else {
            (
                rgba(255, 255, 255, 0.03),
                rgba(255, 255, 255, 0.14),
                TEXT_MUTED,
                "Drop files on the island",
            )
        };
        d2d.fill_round_rect(dz.x, dz.y, dz.w, dz.h, 14.0, fill);
        d2d.draw_round_rect(dz.x, dz.y, dz.w, dz.h, 14.0, edge, 1.4);
        draw_icon_shelf_folder(d2d, dz.cx(), dz.cy() - 16.0, 11.0, icon);
        d2d.draw_text(
            line1,
            dz.x,
            dz.cy() + 2.0,
            dz.w,
            18.0,
            TEXT_SECONDARY,
            &d2d.font_small,
            1,
        );
        d2d.draw_text(
            "Kept as links · drag out to share",
            dz.x,
            dz.cy() + 20.0,
            dz.w,
            16.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            1,
        );
    } else {
        let row_h = 32.0;
        let rows = (lr.h / row_h).floor().max(1.0) as usize;
        hits.scroll_area2 = Some(lr);
        hits.scroll_max2 = data.shelf.len().saturating_sub(rows);
        let start = data.scroll2.min(hits.scroll_max2);
        for (row, it) in data.shelf.iter().skip(start).take(rows).enumerate() {
            let i = start + row;
            let r = Rect::new(lr.x, lr.y + row as f32 * row_h, lr.w, row_h - 4.0);
            let hov = hits.hovered(r);
            if hov {
                d2d.fill_round_rect(r.x, r.y, r.w, r.h, 10.0, CARD_BG_HOVER);
            }
            let ext = it
                .name
                .rsplit('.')
                .next()
                .filter(|e| e.len() <= 4 && *e != it.name)
                .unwrap_or("")
                .to_ascii_uppercase();
            let badge_col = name_color(&ext);
            d2d.fill_round_rect(
                r.x + 6.0,
                r.y + 4.0,
                30.0,
                r.h - 8.0,
                6.0,
                with_alpha(badge_col, 0.2),
            );
            if ext.is_empty() {
                draw_icon_shelf_folder(d2d, r.x + 21.0, r.cy(), 5.5, badge_col);
            } else {
                d2d.draw_text(
                    &ext,
                    r.x + 6.0,
                    r.y + 4.0,
                    30.0,
                    r.h - 8.0,
                    badge_col,
                    &d2d.font_tiny,
                    1,
                );
            }
            d2d.draw_text(
                &it.name,
                r.x + 44.0,
                r.y,
                r.w - 44.0 - 60.0,
                r.h,
                TEXT_PRIMARY,
                &d2d.font_small,
                0,
            );
            if hov {
                let reveal = Rect::new(r.x + r.w - 52.0, r.y + 2.0, 24.0, r.h - 4.0);
                draw_icon_shelf_folder(
                    d2d,
                    reveal.cx(),
                    reveal.cy(),
                    5.0,
                    if hits.hovered(reveal) {
                        TEXT_PRIMARY
                    } else {
                        TEXT_MUTED
                    },
                );
                let rm = Rect::new(r.x + r.w - 26.0, r.y + 2.0, 24.0, r.h - 4.0);
                draw_icon_x(
                    d2d,
                    rm.cx(),
                    rm.cy(),
                    3.5,
                    if hits.hovered(rm) { ROSE } else { TEXT_MUTED },
                );
                hits.push(r, UiAction::OpenShelfItem(i));
                hits.push(reveal, UiAction::RevealShelfItem(i));
                hits.push(rm, UiAction::RemoveShelfItem(i));
            } else {
                d2d.draw_text(
                    &it.size_label,
                    r.x + r.w - 64.0,
                    r.y,
                    56.0,
                    r.h,
                    TEXT_MUTED,
                    &d2d.font_tiny,
                    2,
                );
                hits.push(r, UiAction::OpenShelfItem(i));
            }
        }
        let below = data.shelf.len().saturating_sub(start + rows);
        if below > 0 {
            d2d.draw_text(
                &format!("+{below} more — scroll"),
                lr.x,
                lr.y + lr.h - 12.0,
                lr.w,
                12.0,
                TEXT_MUTED,
                &d2d.font_tiny,
                1,
            );
        }
    }

    card(d2d, right);
    d2d.draw_text(
        "Clipboard",
        right.x + 14.0,
        right.y + 8.0,
        100.0,
        20.0,
        TEXT_PRIMARY,
        &d2d.font_bold,
        0,
    );
    if !data.clips.is_empty() {
        button(
            d2d,
            hits,
            Rect::new(right.x + right.w - 66.0, right.y + 8.0, 54.0, 22.0),
            "Clear",
            Btn::Secondary,
            UiAction::ClearClips,
        );
    }
    let cr = Rect::new(
        right.x + 8.0,
        right.y + 38.0,
        right.w - 16.0,
        right.h - 46.0,
    );
    if data.clips.is_empty() {
        d2d.draw_text(
            "Copied text appears here",
            cr.x,
            cr.y + 30.0,
            cr.w,
            18.0,
            TEXT_MUTED,
            &d2d.font_small,
            1,
        );
        d2d.draw_text(
            "Click an entry to copy it again",
            cr.x,
            cr.y + 48.0,
            cr.w,
            16.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            1,
        );
        return;
    }
    let row_h = 32.0;
    let rows = (cr.h / row_h).floor().max(1.0) as usize;
    hits.scroll_area = Some(cr);
    hits.scroll_max = data.clips.len().saturating_sub(rows);
    let start = data.scroll.min(hits.scroll_max);
    for (i, c) in data.clips.iter().enumerate().skip(start).take(rows) {
        let r = Rect::new(cr.x, cr.y + (i - start) as f32 * row_h, cr.w, row_h - 4.0);
        let hov = hits.hovered(r);
        d2d.fill_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            10.0,
            if hov {
                CARD_BG_HOVER
            } else {
                rgba(255, 255, 255, 0.03)
            },
        );
        d2d.draw_text(
            &c.preview,
            r.x + 10.0,
            r.y,
            r.w - 40.0,
            r.h,
            TEXT_PRIMARY,
            &d2d.font_small,
            0,
        );
        hits.push(r, UiAction::CopyClip(i));
        if hov {
            let rm = Rect::new(r.x + r.w - 26.0, r.y + 2.0, 24.0, r.h - 4.0);
            draw_icon_x(
                d2d,
                rm.cx(),
                rm.cy(),
                3.5,
                if hits.hovered(rm) { ROSE } else { TEXT_MUTED },
            );
            hits.push(rm, UiAction::RemoveClip(i));
        }
    }
}

// ---- Controls ----------------------------------------------------------------

fn draw_controls_tab(d2d: &D2dRenderer, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    let half = (b.w - 12.0) * 0.5;
    // Volume
    let vr = Rect::new(b.x, b.y, half, 44.0);
    slider_thick(
        d2d,
        hits,
        vr,
        if data.master_muted {
            0.0
        } else {
            data.master_vol
        },
        if data.master_muted {
            rgba(120, 120, 130, 1.0)
        } else {
            PILL_WHITE
        },
        SLIDER_VOLUME,
        0,
    );
    let mute = Rect::new(vr.x + 4.0, vr.y + 4.0, 36.0, 36.0);
    let filled_past_icon = !data.master_muted && data.master_vol * vr.w > 40.0;
    draw_icon_speaker(
        d2d,
        mute.cx(),
        mute.cy(),
        8.0,
        if filled_past_icon {
            ICON_ON_WHITE
        } else {
            TEXT_PRIMARY
        },
        data.master_muted,
    );
    hits.push(mute, UiAction::ToggleMasterMute);
    let vtxt = if data.master_muted {
        "Muted".to_string()
    } else {
        format!("{}%", (data.master_vol * 100.0).round() as i32)
    };
    let past_text = !data.master_muted && data.master_vol > 0.86;
    d2d.draw_text(
        &vtxt,
        vr.x + vr.w - 64.0,
        vr.y,
        52.0,
        vr.h,
        if past_text {
            ICON_ON_WHITE
        } else {
            TEXT_PRIMARY
        },
        &d2d.font_semibold,
        2,
    );

    // Brightness
    let br = Rect::new(b.x + half + 12.0, b.y, half, 44.0);
    if data.brightness.supported {
        slider_thick(
            d2d,
            hits,
            br,
            data.brightness.level,
            AMBER,
            SLIDER_BRIGHTNESS,
            0,
        );
        draw_icon_sun(
            d2d,
            br.x + 22.0,
            br.cy(),
            8.0,
            if data.brightness.level * br.w > 40.0 {
                ICON_ON_WHITE
            } else {
                TEXT_PRIMARY
            },
        );
        d2d.draw_text(
            &format!("{}%", (data.brightness.level * 100.0).round() as i32),
            br.x + br.w - 64.0,
            br.y,
            52.0,
            br.h,
            if data.brightness.level > 0.86 {
                ICON_ON_WHITE
            } else {
                TEXT_PRIMARY
            },
            &d2d.font_semibold,
            2,
        );
    } else {
        d2d.fill_round_rect(br.x, br.y, br.w, br.h, 22.0, TRACK_BG);
        draw_icon_sun(d2d, br.x + 22.0, br.cy(), 8.0, TEXT_MUTED);
        d2d.draw_text(
            "Brightness not adjustable on this display",
            br.x + 42.0,
            br.y,
            br.w - 54.0,
            br.h,
            TEXT_MUTED,
            &d2d.font_tiny,
            0,
        );
    }

    // App mixer
    let mix_h = b.h - 56.0;
    let mr = Rect::new(b.x, b.y + 56.0, b.w, mix_h);
    card(d2d, mr);
    d2d.draw_text(
        "App volume",
        mr.x + 14.0,
        mr.y + 6.0,
        200.0,
        20.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    let st = format!(
        "CPU {}%   RAM {}%   C: {}%",
        (data.sys.cpu * 100.0).round() as i32,
        (data.sys.ram * 100.0).round() as i32,
        (data.sys.disk * 100.0).round() as i32
    );
    d2d.draw_text(
        &st,
        mr.x + mr.w - 314.0,
        mr.y + 6.0,
        300.0,
        20.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        2,
    );
    let net = format!(
        "\u{2193} {}   \u{2191} {}",
        crate::modules::sysstats::fmt_rate(data.sys.net_down),
        crate::modules::sysstats::fmt_rate(data.sys.net_up)
    );
    d2d.draw_text(
        &net,
        mr.x + 14.0 + 80.0,
        mr.y + 6.0,
        220.0,
        20.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    if let Some((name, f)) = &data.top_proc {
        let t = format!(
            "Busiest: {} {}%",
            name.trim_end_matches(".exe"),
            (f * 100.0).round() as i32
        );
        d2d.draw_text(
            &t,
            mr.x + mr.w - 200.0,
            mr.y + mr.h - 20.0,
            186.0,
            16.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            2,
        );
    }
    draw_sparkline(
        d2d,
        data.sys_hist,
        mr.x + 14.0,
        mr.y + mr.h - 22.0,
        120.0,
        16.0,
    );
    let row_h = 32.0;
    let rows = ((mr.h - 30.0) / row_h).floor().max(1.0) as usize;
    hits.scroll_area = Some(mr);
    hits.scroll_max = data.app_sessions.len().saturating_sub(rows);
    if data.app_sessions.is_empty() {
        d2d.draw_text(
            "No apps are playing audio",
            mr.x,
            mr.y + 30.0,
            mr.w,
            20.0,
            TEXT_MUTED,
            &d2d.font_small,
            1,
        );
    }
    let start = data.scroll.min(hits.scroll_max);
    for (i, s) in data.app_sessions.iter().skip(start).take(rows).enumerate() {
        let ry = mr.y + 28.0 + i as f32 * row_h;
        let mono = name_color(&s.name);
        let mb = Rect::new(mr.x + 12.0, ry + 3.0, 24.0, 24.0);
        d2d.fill_circle(
            mb.cx(),
            mb.cy(),
            12.0,
            with_alpha(mono, if hits.hovered(mb) { 0.4 } else { 0.22 }),
        );
        if s.muted {
            draw_icon_speaker(d2d, mb.cx(), mb.cy(), 6.0, ROSE, true);
        } else {
            let initial: String = s
                .name
                .chars()
                .next()
                .map(|c| c.to_uppercase().collect())
                .unwrap_or_default();
            d2d.draw_text(
                &initial,
                mb.x,
                mb.y,
                mb.w,
                mb.h,
                mono,
                &d2d.font_semibold,
                1,
            );
        }
        hits.push(mb, UiAction::ToggleAppMute(s.pid));
        d2d.draw_text(
            &s.name,
            mr.x + 44.0,
            ry,
            130.0,
            30.0,
            if s.muted { TEXT_MUTED } else { TEXT_PRIMARY },
            &d2d.font_small,
            0,
        );
        slider_thin(
            d2d,
            hits,
            Rect::new(mr.x + 180.0, ry + 10.0, mr.w - 180.0 - 60.0, 10.0),
            s.volume,
            if s.muted { TEXT_MUTED } else { mono },
            SLIDER_APP,
            s.pid,
        );
        d2d.draw_text(
            &format!("{}%", (s.volume * 100.0).round() as i32),
            mr.x + mr.w - 54.0,
            ry,
            42.0,
            30.0,
            TEXT_SECONDARY,
            &d2d.font_small,
            2,
        );
    }
}

/// Mute / deafen card on the Home tab (the Discord tab has the full controls).
fn draw_discord_card(d2d: &D2dRenderer, hits: &mut UiHitMap, data: &ShellData<'_>, dr: Rect) {
    card_tinted(d2d, dr, DISCORD_BLURPLE, 0.18);
    let dot = if data.discord.in_voice() {
        EMERALD
    } else {
        DISCORD_BLURPLE
    };
    d2d.fill_glow(dr.x + 24.0, dr.cy(), 14.0, 14.0, with_alpha(dot, 0.35));
    d2d.fill_circle(dr.x + 24.0, dr.cy(), 5.0, dot);
    let status = if data.discord.in_voice() {
        "In voice"
    } else if data.discord.discord_running {
        "Not in a call"
    } else {
        "Not running"
    };
    d2d.draw_text(
        "Discord",
        dr.x + 44.0,
        dr.y + 5.0,
        220.0,
        18.0,
        TEXT_PRIMARY,
        &d2d.font_semibold,
        0,
    );
    d2d.draw_text(
        status,
        dr.x + 44.0,
        dr.y + 21.0,
        220.0,
        16.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    use crate::modules::discord::RpcStatus;
    let right_btn = Rect::new(dr.x + dr.w - 196.0, dr.y + 7.0, 188.0, 30.0);
    if !data.discord.discord_running {
        d2d.draw_text(
            "Open Discord to use controls",
            right_btn.x - 40.0,
            dr.y,
            right_btn.w + 40.0,
            dr.h,
            TEXT_MUTED,
            &d2d.font_small,
            2,
        );
        return;
    }
    match &data.discord.rpc {
        RpcStatus::Ready => {
            let mute = Rect::new(dr.x + dr.w - 196.0, dr.y + 7.0, 92.0, 30.0);
            let deaf = Rect::new(dr.x + dr.w - 98.0, dr.y + 7.0, 90.0, 30.0);
            button(
                d2d,
                hits,
                mute,
                if data.discord.muted { "Unmute" } else { "Mute" },
                if data.discord.muted {
                    Btn::Tinted(ROSE)
                } else {
                    Btn::Secondary
                },
                UiAction::DiscordMute,
            );
            button(
                d2d,
                hits,
                deaf,
                if data.discord.deafened {
                    "Undeafen"
                } else {
                    "Deafen"
                },
                if data.discord.deafened {
                    Btn::Tinted(ROSE)
                } else {
                    Btn::Secondary
                },
                UiAction::DiscordDeafen,
            );
        }
        RpcStatus::NeedsSetup => button(
            d2d,
            hits,
            right_btn,
            "Link in Settings",
            Btn::Tinted(DISCORD_BLURPLE),
            UiAction::SelectTab(ExpandedTab::Settings),
        ),
        RpcStatus::Authorizing => {
            d2d.draw_text(
                "Click Authorize in Discord…",
                right_btn.x - 40.0,
                dr.y,
                right_btn.w + 40.0,
                dr.h,
                AMBER,
                &d2d.font_small,
                2,
            );
        }
        RpcStatus::Offline => {
            d2d.draw_text(
                "Connecting to Discord…",
                right_btn.x - 40.0,
                dr.y,
                right_btn.w + 40.0,
                dr.h,
                TEXT_MUTED,
                &d2d.font_small,
                2,
            );
        }
        RpcStatus::Error(e) => {
            let short: String = e.chars().take(34).collect();
            d2d.draw_text(
                &short,
                right_btn.x - 60.0,
                dr.y,
                right_btn.w + 60.0,
                dr.h,
                ROSE,
                &d2d.font_tiny,
                2,
            );
        }
    }
}

// ---- Discord -----------------------------------------------------------------

fn draw_discord_tab(d2d: &D2dRenderer, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    use crate::modules::discord::RpcStatus;
    let dc = data.discord;
    let live = dc.in_voice();
    let ready = dc.rpc == RpcStatus::Ready;

    // Header: where you are, and the call controls.
    let top = Rect::new(b.x, b.y, b.w, 52.0);
    card_tinted(d2d, top, DISCORD_BLURPLE, 0.22);
    let dot = if live { EMERALD } else { DISCORD_BLURPLE };
    d2d.fill_glow(top.x + 28.0, top.cy(), 16.0, 16.0, with_alpha(dot, 0.4));
    d2d.fill_circle(top.x + 28.0, top.cy(), 5.5, dot);
    let (title, sub): (String, String) = if !dc.discord_running {
        ("Discord".into(), "Not running".into())
    } else if !ready {
        ("Discord".into(), "Not linked yet".into())
    } else if let Some(ch) = &dc.channel {
        (
            ch.clone(),
            format!(
                "In voice  ·  {} {}",
                dc.users.len(),
                if dc.users.len() == 1 {
                    "person"
                } else {
                    "people"
                }
            ),
        )
    } else {
        ("Discord".into(), "Not in a call".into())
    };
    let btn_zone = if ready {
        100.0 + 96.0 + 88.0 + if live { 82.0 } else { 0.0 }
    } else {
        0.0
    };
    d2d.draw_text(
        &title,
        top.x + 46.0,
        top.y + 8.0,
        top.w - 56.0 - btn_zone,
        20.0,
        TEXT_PRIMARY,
        &d2d.font_semibold,
        0,
    );
    d2d.draw_text(
        &sub,
        top.x + 46.0,
        top.y + 28.0,
        top.w - 56.0 - btn_zone,
        16.0,
        if live { EMERALD } else { TEXT_MUTED },
        &d2d.font_tiny,
        0,
    );
    if ready {
        let by = top.y + 11.0;
        let mut x = top.x + top.w - 10.0;
        if live {
            x -= 76.0;
            button(
                d2d,
                hits,
                Rect::new(x, by, 76.0, 30.0),
                "Leave",
                Btn::Tinted(ROSE),
                UiAction::DiscordLeave,
            );
            x -= 6.0;
        }
        x -= 90.0;
        button(
            d2d,
            hits,
            Rect::new(x, by, 90.0, 30.0),
            if dc.deafened { "Undeafen" } else { "Deafen" },
            if dc.deafened {
                Btn::Tinted(ROSE)
            } else {
                Btn::Secondary
            },
            UiAction::DiscordDeafen,
        );
        x -= 6.0;
        x -= 84.0;
        button(
            d2d,
            hits,
            Rect::new(x, by, 84.0, 30.0),
            if dc.muted { "Unmute" } else { "Mute" },
            if dc.muted {
                Btn::Tinted(ROSE)
            } else {
                Btn::Secondary
            },
            UiAction::DiscordMute,
        );
    }

    let body = Rect::new(b.x, top.y + top.h + 8.0, b.w, b.h - top.h - 8.0);
    if !ready {
        card(d2d, body);
        let (msg, col, action): (&str, D2D1_COLOR_F, Option<(&str, UiAction)>) = if !dc
            .discord_running
        {
            ("Open Discord to use these controls", TEXT_SECONDARY, None)
        } else {
            match &dc.rpc {
                RpcStatus::NeedsSetup => (
                    "Link Discord once to get mute, deafen and per-person volume",
                    TEXT_SECONDARY,
                    Some(("Open Settings", UiAction::SelectTab(ExpandedTab::Settings))),
                ),
                RpcStatus::Authorizing => ("Click Authorize in the Discord window", AMBER, None),
                RpcStatus::Error(_) => (
                    "Discord refused the link",
                    ROSE,
                    Some(("Open Settings", UiAction::SelectTab(ExpandedTab::Settings))),
                ),
                _ => ("Connecting to Discord…", TEXT_SECONDARY, None),
            }
        };
        let cy = body.cy() - if action.is_some() { 22.0 } else { 6.0 };
        d2d.draw_text(
            msg,
            body.x,
            cy - 10.0,
            body.w,
            22.0,
            col,
            &d2d.font_small,
            1,
        );
        if let RpcStatus::Error(e) = &dc.rpc {
            let short: String = e.chars().take(70).collect();
            d2d.draw_text(
                &short,
                body.x + 10.0,
                cy + 12.0,
                body.w - 20.0,
                16.0,
                TEXT_MUTED,
                &d2d.font_tiny,
                1,
            );
        }
        if let Some((label, act)) = action {
            button(
                d2d,
                hits,
                Rect::new(body.cx() - 62.0, cy + 36.0, 124.0, 30.0),
                label,
                Btn::Tinted(DISCORD_BLURPLE),
                act,
            );
        }
        return;
    }

    // Your own Discord mic / speaker sliders.
    let vc = Rect::new(body.x, body.y, body.w, 40.0);
    card(d2d, vc);
    let colw = (vc.w - 14.0 * 3.0) * 0.5;
    for (k, (label, ratio, kind, txt)) in [
        (
            "Mic",
            dc.input_vol / 100.0,
            SLIDER_DC_IN,
            format!("{}%", dc.input_vol.round() as i32),
        ),
        (
            "Speakers",
            dc.output_vol / 200.0,
            SLIDER_DC_OUT,
            format!("{}%", dc.output_vol.round() as i32),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let cx = vc.x + 14.0 + k as f32 * (colw + 14.0);
        d2d.draw_text(
            label,
            cx,
            vc.y,
            64.0,
            vc.h,
            TEXT_SECONDARY,
            &d2d.font_small,
            0,
        );
        let sl = Rect::new(cx + 66.0, vc.cy() - 5.0, colw - 66.0 - 46.0, 10.0);
        slider_thin(
            d2d,
            hits,
            sl,
            ratio,
            if k == 0 { SKY } else { DISCORD_BLURPLE },
            kind,
            0,
        );
        d2d.draw_text(
            &txt,
            cx + colw - 42.0,
            vc.y,
            42.0,
            vc.h,
            TEXT_SECONDARY,
            &d2d.font_small,
            2,
        );
    }

    // Everyone in the call, each with their own volume.
    let pr = Rect::new(
        body.x,
        vc.y + vc.h + 8.0,
        body.w,
        (body.h - vc.h - 8.0).max(60.0),
    );
    card(d2d, pr);
    if !live {
        d2d.draw_text(
            "Join a voice channel and everyone in it shows up here",
            pr.x,
            pr.cy() - 10.0,
            pr.w,
            20.0,
            TEXT_MUTED,
            &d2d.font_small,
            1,
        );
        return;
    }
    d2d.draw_text(
        "In the call",
        pr.x + 14.0,
        pr.y + 6.0,
        150.0,
        18.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    d2d.draw_text(
        "Sliders change how loud someone is for you only",
        pr.x + 14.0,
        pr.y + 6.0,
        pr.w - 28.0,
        18.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        2,
    );
    // Grid of tiles: avatar + name on top, that person's volume underneath.
    let list = Rect::new(pr.x + 10.0, pr.y + 26.0, pr.w - 20.0, pr.h - 32.0);
    let (cols, gap, tile_h) = (
        if dc.users.len() <= 4 { 2usize } else { 3usize },
        8.0_f32,
        66.0_f32,
    );
    let tile_w = (list.w - gap * (cols as f32 - 1.0)) / cols as f32;
    let total_rows = dc.users.len().div_ceil(cols);
    let vis_rows = (((list.h + gap) / (tile_h + gap)).floor() as usize).max(1);
    hits.scroll_area = Some(list);
    hits.scroll_max = total_rows.saturating_sub(vis_rows);
    let first_row = data.scroll.min(hits.scroll_max);
    for (i, u) in dc.users.iter().enumerate() {
        let (row, col) = (i / cols, i % cols);
        if row < first_row || row >= first_row + vis_rows {
            continue;
        }
        let t = Rect::new(
            list.x + col as f32 * (tile_w + gap),
            list.y + (row - first_row) as f32 * (tile_h + gap),
            tile_w,
            tile_h,
        );
        let mono = name_color(&u.name);
        card_tinted(
            d2d,
            t,
            if u.speaking { EMERALD } else { mono },
            if u.speaking { 0.16 } else { 0.10 },
        );
        if u.speaking {
            d2d.draw_round_rect(
                t.x + 0.5,
                t.y + 0.5,
                t.w - 1.0,
                t.h - 1.0,
                12.0,
                with_alpha(EMERALD, 0.55),
                1.2,
            );
        }
        let av = Rect::new(t.x + 10.0, t.y + 8.0, 32.0, 32.0);
        d2d.fill_circle(
            av.cx(),
            av.cy(),
            16.0,
            with_alpha(
                mono,
                if !u.is_me && hits.hovered(av) {
                    0.45
                } else {
                    0.26
                },
            ),
        );
        let pic = avatar_bitmap(d2d, u);
        if let Some(b) = &pic {
            d2d.draw_bitmap_rounded(
                b,
                av.x,
                av.y,
                av.w,
                av.h,
                16.0,
                if u.muted && !u.is_me { 0.35 } else { 1.0 },
            );
        }
        // Discord-style speaking ring: a green circle around the avatar while they talk.
        if u.speaking {
            d2d.fill_glow(av.cx(), av.cy(), 24.0, 24.0, with_alpha(EMERALD, 0.30));
            d2d.draw_circle(av.cx(), av.cy(), 18.5, EMERALD, 2.4);
        }
        if u.muted && !u.is_me {
            draw_icon_speaker(d2d, av.cx(), av.cy(), 6.0, ROSE, true);
        } else if pic.is_none() {
            let initial: String = u
                .name
                .chars()
                .next()
                .map(|c| c.to_uppercase().collect())
                .unwrap_or_default();
            d2d.draw_text(
                &initial,
                av.x,
                av.y,
                av.w,
                av.h,
                mono,
                &d2d.font_semibold,
                1,
            );
        }
        if !u.is_me {
            hits.push(av, UiAction::DiscordMuteUser(i as u32));
        }
        // Their own mic / headset state, top-right of the tile.
        let icon_w = if u.self_deaf || u.self_mute {
            20.0
        } else {
            0.0
        };
        if u.self_deaf {
            draw_icon_headphones(d2d, t.x + t.w - 16.0, av.cy(), 6.0, ROSE, true);
        } else if u.self_mute {
            draw_icon_mic(d2d, t.x + t.w - 16.0, av.cy(), 6.0, ROSE, true);
        }
        let shown = if u.is_me {
            format!("{} (you)", u.name)
        } else {
            u.name.clone()
        };
        let shown = fit_text(d2d, &shown, &d2d.font_small, t.w - 60.0 - icon_w);
        d2d.draw_text(
            &shown,
            t.x + 50.0,
            av.y,
            t.w - 54.0 - icon_w,
            av.h,
            if u.muted { TEXT_MUTED } else { TEXT_PRIMARY },
            &d2d.font_small,
            0,
        );
        if u.is_me {
            d2d.draw_text(
                if u.speaking {
                    "Speaking"
                } else {
                    "Use Mic / Speakers above"
                },
                t.x + 12.0,
                t.y + 44.0,
                t.w - 24.0,
                16.0,
                if u.speaking { EMERALD } else { TEXT_MUTED },
                &d2d.font_tiny,
                0,
            );
            continue;
        }
        let sl = Rect::new(t.x + 12.0, t.y + 50.0, t.w - 24.0 - 38.0, 10.0);
        slider_thin(
            d2d,
            hits,
            sl,
            u.volume / 200.0,
            if u.muted { TEXT_MUTED } else { mono },
            SLIDER_DC_USER,
            i as u32,
        );
        // Tick at 100 %: Discord's normal level.
        d2d.fill_rect(
            sl.x + sl.w * 0.5 - 0.5,
            sl.cy() - 4.0,
            1.0,
            8.0,
            rgba(255, 255, 255, 0.28),
        );
        let txt = if u.muted {
            "Muted".to_string()
        } else {
            format!("{}%", u.volume.round() as i32)
        };
        d2d.draw_text(
            &txt,
            t.x + t.w - 46.0,
            t.y + 44.0,
            38.0,
            22.0,
            TEXT_SECONDARY,
            &d2d.font_tiny,
            2,
        );
    }
}

thread_local! {
    static AVATAR_BMPS: std::cell::RefCell<std::collections::HashMap<String, (u32, ID2D1Bitmap)>> = Default::default();
}

/// Device bitmap of a voice user's avatar (None while it is still downloading).
fn avatar_bitmap(d2d: &D2dRenderer, u: &crate::modules::discord::VoiceUser) -> Option<ID2D1Bitmap> {
    let key = crate::modules::discord::avatar_key(u);
    let gen = d2d.generation.get();
    if let Some(b) = AVATAR_BMPS.with(|m| {
        m.borrow()
            .get(&key)
            .filter(|(g, _)| *g == gen)
            .map(|(_, b)| b.clone())
    }) {
        return Some(b);
    }
    let img = crate::modules::discord::avatar_for(u)?;
    let bmp = d2d.create_bitmap(img.w, img.h, &img.bgra)?;
    AVATAR_BMPS.with(|m| m.borrow_mut().insert(key, (gen, bmp.clone())));
    Some(bmp)
}

// ---- Settings ----------------------------------------------------------------

/// Settings window size in DIPs (client area).
pub const SETTINGS_W: f32 = 760.0;
pub const SETTINGS_H: f32 = 680.0;
/// Number of pages in the Settings window (snapshots render each).
pub const SETTINGS_PAGE_COUNT: usize = 7;
const SIDEBAR_W: f32 = 196.0;

/// (label, subtitle) of each settings page, in sidebar order.
const SETTINGS_PAGES: [(&str, &str); SETTINGS_PAGE_COUNT] = [
    ("General", "How Islet starts, hides and what keys it answers to"),
    ("Behaviour", "Timing and placement of the island"),
    ("Alerts", "What pops out of the island, and for how long"),
    ("Appearance", "Make the island look and feel like yours"),
    ("Music & Focus", "Lyrics, water and focus timer"),
    ("Integrations", "Link the apps Islet can control"),
    ("About", "Version, updates and credits"),
];

fn settings_page_icon(page: usize, d2d: &D2dRenderer, cx: f32, cy: f32, col: D2D1_COLOR_F) {
    match page {
        0 => draw_icon_gear(d2d, cx, cy, 7.5, col),
        1 => draw_icon_sliders_hud(d2d, cx, cy, 7.5, col),
        2 => draw_icon_timer_dial(d2d, cx, cy, 7.5, col),
        3 => draw_icon_layers(d2d, cx, cy, 7.5, col),
        4 => draw_icon_music(d2d, cx, cy, 7.5, col),
        5 => draw_icon_widgets(d2d, cx, cy, 7.5, col),
        _ => draw_icon_check(d2d, cx, cy, 7.5, col),
    }
}

/// The standalone Settings window: a sidebar of pages and the selected page beside it.
pub fn draw_settings_window(
    d2d: &D2dRenderer,
    cfg: &AppConfig,
    data: &ShellData<'_>,
    w: f32,
    h: f32,
    hits: &mut UiHitMap,
) {
    hits.clear();
    let page = (data.settings_page as usize).min(SETTINGS_PAGES.len() - 1);
    d2d.fill_rect(0.0, 0.0, w, h, rgba(11, 13, 21, 1.0));
    d2d.fill_glow(w * 0.55, 0.0, w * 0.5, 160.0, rgba(132, 118, 255, 0.18));
    d2d.fill_glow(w * 0.95, h, w * 0.45, 170.0, rgba(60, 160, 255, 0.10));

    // Sidebar.
    d2d.fill_rect(0.0, 0.0, SIDEBAR_W, h, rgba(255, 255, 255, 0.028));
    d2d.fill_rect(SIDEBAR_W - 1.0, 0.0, 1.0, h, rgba(255, 255, 255, 0.06));
    d2d.fill_round_rect_v(
        22.0,
        26.0,
        38.0,
        20.0,
        10.0,
        rgba(40, 42, 58, 1.0),
        rgba(6, 7, 12, 1.0),
    );
    d2d.draw_round_rect(22.0, 26.0, 38.0, 20.0, 10.0, rgba(255, 255, 255, 0.22), 1.0);
    d2d.fill_circle(49.0, 36.0, 3.2, rgba(132, 118, 255, 1.0));
    d2d.draw_text(
        "Islet",
        70.0,
        22.0,
        100.0,
        28.0,
        TEXT_PRIMARY,
        &d2d.font_semibold,
        0,
    );
    d2d.draw_text(
        &format!("Settings  ·  v{}", env!("CARGO_PKG_VERSION")),
        24.0,
        56.0,
        SIDEBAR_W - 36.0,
        16.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    for (i, (name, _)) in SETTINGS_PAGES.iter().enumerate() {
        let r = Rect::new(12.0, 92.0 + i as f32 * 44.0, SIDEBAR_W - 24.0, 38.0);
        let active = i == page;
        let hov = hits.hovered(r);
        if active {
            d2d.fill_round_rect_v(
                r.x,
                r.y,
                r.w,
                r.h,
                12.0,
                rgba(255, 255, 255, 0.17),
                rgba(255, 255, 255, 0.07),
            );
            d2d.draw_round_rect_v(
                r.x,
                r.y,
                r.w,
                r.h,
                12.0,
                rgba(255, 255, 255, 0.24),
                rgba(255, 255, 255, 0.04),
                1.0,
            );
            d2d.fill_round_rect(
                r.x + 1.0,
                r.cy() - 8.0,
                3.0,
                16.0,
                1.5,
                rgba(150, 138, 255, 1.0),
            );
        } else if hov {
            d2d.fill_round_rect(r.x, r.y, r.w, r.h, 12.0, rgba(255, 255, 255, 0.06));
        }
        let col = if active || hov {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        };
        settings_page_icon(i, d2d, r.x + 24.0, r.cy(), col);
        d2d.draw_text(
            name,
            r.x + 46.0,
            r.y,
            r.w - 52.0,
            r.h,
            col,
            if active {
                &d2d.font_semibold
            } else {
                &d2d.font_small
            },
            0,
        );
        hits.push(r, UiAction::SettingsPage(i as u8));
    }
    d2d.draw_text(
        "Esc closes this window",
        24.0,
        h - 34.0,
        SIDEBAR_W - 36.0,
        16.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );

    // Page header + body.
    let cx = SIDEBAR_W + 28.0;
    let cw = w - cx - 28.0;
    d2d.draw_text(
        SETTINGS_PAGES[page].0,
        cx,
        20.0,
        cw,
        34.0,
        TEXT_PRIMARY,
        &d2d.font_title,
        0,
    );
    d2d.draw_text(
        SETTINGS_PAGES[page].1,
        cx,
        56.0,
        cw,
        18.0,
        TEXT_MUTED,
        &d2d.font_small,
        0,
    );
    // Scrollable body: pages draw top-down from `body.y`; we shift by the scroll offset, clip to
    // the visible band, then derive the scroll range from the lowest control that was placed.
    let view = Rect::new(cx - 8.0, 88.0, cw + 16.0, h - 88.0);
    let scroll = data.scroll as f32;
    let body = Rect::new(cx, 92.0 - scroll, cw - 12.0, h - 92.0 - 20.0);
    let first = hits.buttons.len();
    let first_sl = hits.sliders.len();
    d2d.push_clip(view.x, view.y, view.w, view.h);
    match page {
        0 => settings_general(d2d, cfg, data, body, hits),
        1 => settings_behaviour(d2d, cfg, body, hits),
        2 => settings_alerts(d2d, cfg, body, hits),
        3 => settings_appearance(d2d, cfg, body, hits),
        4 => settings_music_focus(d2d, cfg, body, hits),
        5 => settings_integrations(d2d, data, body, hits),
        _ => settings_about(d2d, cfg, data, body, hits),
    }
    d2d.pop_clip();
    let mut bottom = 0.0f32;
    for (r, _) in &hits.buttons[first..] {
        bottom = bottom.max(r.y + r.h);
    }
    for (r, _, _) in &hits.sliders[first_sl..] {
        bottom = bottom.max(r.y + r.h);
    }
    let content_h = bottom + scroll - 92.0 + 28.0;
    let visible_h = h - 92.0;
    let max_scroll = (content_h - visible_h).max(0.0);
    hits.scroll_max = max_scroll as usize;
    // Controls scrolled out of view must not take clicks.
    let clip = |r: &mut Rect| -> bool {
        let (x0, y0) = (r.x.max(view.x), r.y.max(view.y));
        let (x1, y1) = ((r.x + r.w).min(view.x + view.w), (r.y + r.h).min(view.y + view.h));
        if x1 <= x0 || y1 <= y0 {
            return false;
        }
        *r = Rect::new(x0, y0, x1 - x0, y1 - y0);
        true
    };
    let mut keep = first;
    for i in first..hits.buttons.len() {
        let mut item = hits.buttons[i];
        if clip(&mut item.0) {
            hits.buttons[keep] = item;
            keep += 1;
        }
    }
    hits.buttons.truncate(keep);
    let mut keep = first_sl;
    for i in first_sl..hits.sliders.len() {
        let mut item = hits.sliders[i];
        if clip(&mut item.0) {
            hits.sliders[keep] = item;
            keep += 1;
        }
    }
    hits.sliders.truncate(keep);
    if max_scroll > 0.0 {
        let track_y = 96.0;
        let track_h = h - track_y - 16.0;
        let thumb_h = (track_h * visible_h / content_h).max(32.0);
        let ty = track_y + (track_h - thumb_h) * (scroll / max_scroll);
        d2d.fill_round_rect(w - 10.0, ty, 4.0, thumb_h, 2.0, rgba(255, 255, 255, 0.22));
    }
}

/// A numeric row: title + description, with a `−  value  +` stepper on the right.
fn stepper_row(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    r: Rect,
    title: &str,
    desc: &str,
    value: &str,
    knob: Knob,
) {
    d2d.draw_text(title, r.x + 18.0, r.y + 10.0, r.w - 240.0, 20.0, TEXT_PRIMARY, &d2d.font_small, 0);
    d2d.draw_text(desc, r.x + 18.0, r.y + 30.0, r.w - 240.0, 16.0, TEXT_MUTED, &d2d.font_tiny, 0);
    let (bw, vw) = (30.0, 84.0);
    let x0 = r.x + r.w - 16.0 - (bw * 2.0 + vw + 8.0);
    let y0 = r.cy() - 15.0;
    let minus = Rect::new(x0, y0, bw, 30.0);
    let plus = Rect::new(x0 + bw + vw + 8.0, y0, bw, 30.0);
    for (b, label, d) in [(minus, "−", -1i8), (plus, "+", 1i8)] {
        let hov = hits.hovered(b);
        glass(d2d, b, 15.0, if hov { 1.6 } else { 1.0 });
        d2d.draw_text(label, b.x, b.y, b.w, b.h, TEXT_PRIMARY, &d2d.font_semibold, 1);
        hits.push(b, UiAction::Adjust(knob, d));
    }
    d2d.draw_text(value, x0 + bw + 4.0, y0, vw, 30.0, TEXT_PRIMARY, &d2d.font_small, 1);
}

/// Display text for a knob's current value.
fn knob_text(cfg: &AppConfig, k: Knob) -> String {
    match k {
        Knob::HoverOpenDelay => format!("{} ms", cfg.hover_expand_delay_ms),
        Knob::HoverCloseDelay => format!("{} ms", cfg.hover_collapse_delay_ms),
        Knob::TopMargin => format!("{} px", cfg.top_margin_px as i32),
        Knob::MascotIdle => format!("{} s", cfg.mascot_idle_secs),
        Knob::WaterGoal => format!("{} ml", cfg.daily_goal_ml),
        Knob::BottleSize => format!("{} ml", cfg.bottle_size_ml),
        Knob::FocusMins => format!("{} min", cfg.pomodoro_focus_mins),
        Knob::BreakMins => format!("{} min", cfg.pomodoro_short_break_mins),
        Knob::LyricOffset => format!("{:+.1} s", cfg.lyric_offset_ms as f32 / 1000.0),
    }
}

/// A glass card of stepper rows: `(title, description, knob)`.
fn stepper_card(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    cfg: &AppConfig,
    x: f32,
    y: f32,
    w: f32,
    rows: &[(&str, &str, Knob)],
) -> f32 {
    const ROW_H: f32 = 56.0;
    let card = Rect::new(x, y, w, ROW_H * rows.len() as f32);
    glass(d2d, card, 18.0, 1.0);
    for (i, (t, d, k)) in rows.iter().enumerate() {
        let r = Rect::new(x, y + i as f32 * ROW_H, w, ROW_H);
        if i > 0 {
            row_divider(d2d, r);
        }
        stepper_row(d2d, hits, r, t, d, &knob_text(cfg, *k), *k);
    }
    card.h
}

fn settings_behaviour(d2d: &D2dRenderer, cfg: &AppConfig, b: Rect, hits: &mut UiHitMap) {
    section_label(d2d, b.x, b.y, b.w, "OPENING AND CLOSING");
    let h = toggle_card(
        d2d,
        hits,
        b.x,
        b.y + 22.0,
        b.w,
        &[(
            "Open on hover",
            "Off means click the island to open it",
            !cfg.open_click,
            UiAction::ToggleOpenClick,
        )],
    );
    let y = b.y + 22.0 + h + 10.0;
    let h2 = stepper_card(
        d2d,
        hits,
        cfg,
        b.x,
        y,
        b.w,
        &[
            ("Hover to open", "How long the pointer must rest before it opens", Knob::HoverOpenDelay),
            ("Hover to close", "How long after the pointer leaves before it closes", Knob::HoverCloseDelay),
        ],
    );
    let y = y + h2 + 20.0;
    section_label(d2d, b.x, y, b.w, "PLACEMENT");
    let h3 = stepper_card(
        d2d,
        hits,
        cfg,
        b.x,
        y + 22.0,
        b.w,
        &[("Gap from the top", "Space between the island and the screen edge", Knob::TopMargin)],
    );
    let y = y + 22.0 + h3 + 20.0;
    section_label(d2d, b.x, y, b.w, "MOTION");
    let h4 = toggle_card(
        d2d,
        hits,
        b.x,
        y + 22.0,
        b.w,
        &[
            (
                "Snappy animations",
                "Shorter, tighter spring motion",
                cfg.fast_animation,
                UiAction::ToggleFastAnimation,
            ),
            (
                "Mascot",
                "A small companion that appears when the island is idle",
                cfg.mascot_enabled,
                UiAction::ToggleMascot,
            ),
        ],
    );
    let y = y + 22.0 + h4 + 10.0;
    stepper_card(
        d2d,
        hits,
        cfg,
        b.x,
        y,
        b.w,
        &[("Mascot wakes after", "Idle time before the mascot shows up", Knob::MascotIdle)],
    );
}

fn settings_music_focus(d2d: &D2dRenderer, cfg: &AppConfig, b: Rect, hits: &mut UiHitMap) {
    section_label(d2d, b.x, b.y, b.w, "LYRICS");
    let h = stepper_card(
        d2d,
        hits,
        cfg,
        b.x,
        b.y + 22.0,
        b.w,
        &[("Default lyric sync", "Shift for songs without their own offset", Knob::LyricOffset)],
    );
    let y = b.y + 22.0 + h + 20.0;
    section_label(d2d, b.x, y, b.w, "WATER");
    let h2 = stepper_card(
        d2d,
        hits,
        cfg,
        b.x,
        y + 22.0,
        b.w,
        &[
            ("Daily goal", "How much you aim to drink per day", Knob::WaterGoal),
            ("Bottle size", "Amount added by one tap", Knob::BottleSize),
        ],
    );
    let y = y + 22.0 + h2 + 20.0;
    section_label(d2d, b.x, y, b.w, "FOCUS TIMER");
    stepper_card(
        d2d,
        hits,
        cfg,
        b.x,
        y + 22.0,
        b.w,
        &[
            ("Focus length", "Minutes per focus session", Knob::FocusMins),
            ("Break length", "Minutes per short break", Knob::BreakMins),
        ],
    );
}

fn section_label(d2d: &D2dRenderer, x: f32, y: f32, w: f32, text: &str) {
    d2d.draw_text(text, x + 4.0, y, w, 16.0, TEXT_MUTED, &d2d.font_tiny, 0);
}

fn row_divider(d2d: &D2dRenderer, r: Rect) {
    d2d.fill_rect(r.x + 18.0, r.y, r.w - 36.0, 1.0, rgba(255, 255, 255, 0.06));
}

/// One toggle row: title and a one-line description on the left, switch on the right.
fn setting_row(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    r: Rect,
    title: &str,
    desc: &str,
    on: bool,
    action: UiAction,
) {
    let hov = hits.hovered(r);
    if hov {
        d2d.fill_round_rect(
            r.x + 6.0,
            r.y + 3.0,
            r.w - 12.0,
            r.h - 6.0,
            12.0,
            rgba(255, 255, 255, 0.045),
        );
    }
    d2d.draw_text(
        title,
        r.x + 18.0,
        r.y + 8.0,
        r.w - 100.0,
        20.0,
        TEXT_PRIMARY,
        &d2d.font_small,
        0,
    );
    d2d.draw_text(
        desc,
        r.x + 18.0,
        r.y + 28.0,
        r.w - 100.0,
        16.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    let (sw, sh) = (38.0, 22.0);
    let (sx, sy) = (r.x + r.w - 18.0 - sw, r.cy() - sh * 0.5);
    if on {
        d2d.fill_round_rect_v(
            sx,
            sy,
            sw,
            sh,
            sh * 0.5,
            lighten(EMERALD, 0.15),
            rgba(30, 190, 130, 1.0),
        );
    } else {
        d2d.fill_round_rect(sx, sy, sw, sh, sh * 0.5, rgba(255, 255, 255, 0.14));
    }
    let kx = if on {
        sx + sw - sh * 0.5
    } else {
        sx + sh * 0.5
    };
    d2d.fill_circle(kx, sy + sh * 0.5 + 0.8, sh * 0.5 - 2.0, rgba(0, 0, 0, 0.25));
    d2d.fill_circle(kx, sy + sh * 0.5, sh * 0.5 - 2.0, PILL_WHITE);
    hits.push(r, action);
}

/// A card of toggle rows: `(title, description, on, action)`.
fn toggle_card(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    x: f32,
    y: f32,
    w: f32,
    rows: &[(&str, &str, bool, UiAction)],
) -> f32 {
    const ROW_H: f32 = 52.0;
    let card_r = Rect::new(x, y, w, ROW_H * rows.len() as f32);
    glass(d2d, card_r, 18.0, 1.0);
    for (i, (t, d, on, a)) in rows.iter().enumerate() {
        let r = Rect::new(x, y + i as f32 * ROW_H, w, ROW_H);
        if i > 0 {
            row_divider(d2d, r);
        }
        setting_row(d2d, hits, r, t, d, *on, *a);
    }
    card_r.h
}

/// A row with a title/description on the left and a segmented control on the right.
fn choice_row(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    r: Rect,
    title: &str,
    desc: &str,
    seg_w: f32,
    labels: &[&str],
    active: usize,
    action: impl Fn(usize) -> UiAction,
) {
    d2d.draw_text(
        title,
        r.x + 18.0,
        r.y + 10.0,
        r.w - seg_w - 50.0,
        20.0,
        TEXT_PRIMARY,
        &d2d.font_small,
        0,
    );
    d2d.draw_text(
        desc,
        r.x + 18.0,
        r.y + 30.0,
        r.w - seg_w - 50.0,
        16.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    segmented(
        d2d,
        hits,
        Rect::new(r.x + r.w - 16.0 - seg_w, r.cy() - 15.0, seg_w, 30.0),
        labels,
        active,
        action,
    );
}

/// A pill-shaped on/off chip.
fn chip(d2d: &D2dRenderer, hits: &mut UiHitMap, r: Rect, label: &str, on: bool, action: UiAction) {
    let hov = hits.hovered(r);
    if on {
        d2d.fill_round_rect_v(
            r.x,
            r.y,
            r.w,
            r.h,
            r.h * 0.5,
            rgba(255, 255, 255, 0.26),
            rgba(255, 255, 255, 0.12),
        );
        d2d.draw_round_rect_v(
            r.x,
            r.y,
            r.w,
            r.h,
            r.h * 0.5,
            rgba(255, 255, 255, 0.28),
            rgba(255, 255, 255, 0.05),
            1.0,
        );
    } else {
        d2d.fill_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            r.h * 0.5,
            rgba(255, 255, 255, if hov { 0.10 } else { 0.04 }),
        );
    }
    d2d.draw_text(
        label,
        r.x,
        r.y,
        r.w,
        r.h,
        if on { TEXT_PRIMARY } else { TEXT_MUTED },
        &d2d.font_small,
        1,
    );
    hits.push(r, action);
}

fn settings_general(
    d2d: &D2dRenderer,
    cfg: &AppConfig,
    data: &ShellData<'_>,
    b: Rect,
    hits: &mut UiHitMap,
) {
    let h = toggle_card(
        d2d,
        hits,
        b.x,
        b.y,
        b.w,
        &[
            (
                "Open on hover",
                "Expand when the pointer rests on the island; off means click to open",
                !cfg.open_click,
                UiAction::ToggleOpenClick,
            ),
            (
                "Snappy animations",
                "Shorter, tighter spring motion",
                cfg.fast_animation,
                UiAction::ToggleFastAnimation,
            ),
            (
                "Hide in fullscreen apps",
                "Stay out of the way of games and videos",
                cfg.hide_in_fullscreen,
                UiAction::ToggleHideFullscreen,
            ),
            (
                "Hide from screen capture",
                "Keep the island out of recordings and screen sharing",
                cfg.exclude_from_capture,
                UiAction::TogglePrivacy,
            ),
            (
                "Start with Windows",
                "Launch Islet when you sign in",
                data.autostart,
                UiAction::ToggleAutostart,
            ),
        ],
    );
    let y = b.y + h + 18.0;
    section_label(d2d, b.x, y, b.w, "KEYBOARD SHORTCUTS");
    let m = ["Ctrl + Alt", "Ctrl + Shift", "Win + Alt"][cfg.hotkey_mods.min(2) as usize];
    let (kn, ks, kd) = (
        format!("{m} + N"),
        format!("{m} + Space"),
        format!("{m} + D"),
    );
    let keys = [
        (kn.as_str(), "Open or close the island"),
        (ks.as_str(), "Search and command bar"),
        (kd.as_str(), "Hide or show the island"),
    ];
    let r = Rect::new(b.x, y + 22.0, b.w, 36.0 * keys.len() as f32);
    glass(d2d, r, 18.0, 1.0);
    for (i, (k, d)) in keys.iter().enumerate() {
        let row = Rect::new(r.x, r.y + i as f32 * 36.0, r.w, 36.0);
        if i > 0 {
            row_divider(d2d, row);
        }
        let kw = 132.0;
        d2d.fill_round_rect(
            row.x + 16.0,
            row.y + 6.0,
            kw,
            24.0,
            8.0,
            rgba(255, 255, 255, 0.09),
        );
        d2d.draw_text(
            k,
            row.x + 16.0,
            row.y + 6.0,
            kw,
            24.0,
            TEXT_PRIMARY,
            &d2d.font_tiny,
            1,
        );
        d2d.draw_text(
            d,
            row.x + 16.0 + kw + 16.0,
            row.y,
            row.w - kw - 48.0,
            row.h,
            TEXT_SECONDARY,
            &d2d.font_small,
            0,
        );
    }
    let mr = Rect::new(b.x, r.y + r.h + 10.0, b.w, 56.0);
    glass(d2d, mr, 18.0, 1.0);
    choice_row(
        d2d,
        hits,
        mr,
        "Shortcut keys",
        "Modifier keys",
        300.0,
        &["Ctrl+Alt", "Ctrl+Shift", "Win+Alt"],
        cfg.hotkey_mods.min(2) as usize,
        |i| UiAction::SetHotkeyMods(i as u8),
    );
}

fn settings_alerts(d2d: &D2dRenderer, cfg: &AppConfig, b: Rect, hits: &mut UiHitMap) {
    let stays = [1250u64, 1875, 2500, 3750, 5000];
    let cur = stays
        .iter()
        .position(|v| *v >= cfg.peek_duration_ms)
        .unwrap_or(2);
    let r = Rect::new(b.x, b.y, b.w, 64.0);
    glass(d2d, r, 18.0, 1.0);
    choice_row(
        d2d,
        hits,
        r,
        "Alerts stay",
        "How long a peek stays on screen",
        270.0,
        &["0.5×", "0.75×", "1×", "1.5×", "2×"],
        cur,
        |i| UiAction::SetPeekStay(stays[i]),
    );
    let y = b.y + r.h + 18.0;
    section_label(d2d, b.x, y, b.w, "SHOW ALERTS FOR");
    let tc_h = toggle_card(
        d2d,
        hits,
        b.x,
        y + 22.0,
        b.w,
        &[
            (
                "Volume & brightness",
                "A slider peek when you change either",
                cfg.hud_enabled,
                UiAction::ToggleHud,
            ),
            (
                "Downloads",
                "Finished downloads, with an Open button",
                cfg.download_alerts,
                UiAction::ToggleDownloadAlerts,
            ),
            (
                "USB, Bluetooth & network",
                "Plug-ins, connections, VPN and going offline",
                cfg.device_alerts,
                UiAction::ToggleDeviceAlerts,
            ),
            (
                "Charger & battery",
                "Plugged in, unplugged and fully charged (low battery always shows)",
                cfg.power_alerts,
                UiAction::TogglePowerAlerts,
            ),
            (
                "Reminders",
                "Water, task and timer banners",
                cfg.reminder_alerts,
                UiAction::ToggleReminderAlerts,
            ),
            (
                "Caps Lock & layout",
                "When you toggle Caps Lock or switch keyboard layout",
                cfg.key_alerts,
                UiAction::ToggleKeyAlerts,
            ),
            (
                "Quiet hours",
                "In the quiet window only volume, battery and media peeks show",
                cfg.quiet_hours,
                UiAction::ToggleQuietHours,
            ),
            (
                "Reminder sounds",
                "A soft chime with timers and water reminders",
                cfg.chimes_enabled,
                UiAction::ToggleChimes,
            ),
            (
                "Mute / deafen badge",
                "A badge beside the island while you're muted in a call",
                cfg.mute_indicator,
                UiAction::ToggleMuteIndicator,
            ),
        ],
    );
    let qr = Rect::new(b.x, y + 22.0 + tc_h + 10.0, b.w, 56.0);
    glass(d2d, qr, 18.0, 1.0);
    choice_row(
        d2d,
        hits,
        qr,
        "Quiet window",
        "When quiet hours apply",
        230.0,
        &["22–07", "23–08", "00–06"],
        cfg.quiet_window.min(2) as usize,
        |i| UiAction::SetQuietWindow(i as u8),
    );
    // Discord call speakers beside the island.
    let sy = qr.y + qr.h + 18.0;
    section_label(d2d, b.x, sy, b.w, "DISCORD SPEAKERS");
    let sr = Rect::new(b.x, sy + 22.0, b.w, 56.0 * 2.0);
    glass(d2d, sr, 18.0, 1.0);
    choice_row(
        d2d,
        hits,
        Rect::new(sr.x, sr.y, sr.w, 56.0),
        "Show speakers",
        "Profile pictures right of the island during a call",
        300.0,
        &["Off", "When talking", "Always"],
        cfg.speaker_mode.min(2) as usize,
        |i| UiAction::SetSpeakerMode(i as u8),
    );
    choice_row(
        d2d,
        hits,
        Rect::new(sr.x, sr.y + 56.0, sr.w, 56.0),
        "Max shown",
        "Beyond this, the rest fold into one +N chip",
        300.0,
        &["1", "2", "3", "4", "5", "6"],
        (cfg.speaker_max.clamp(1, 6) - 1) as usize,
        |i| UiAction::SetSpeakerMax(i as u8 + 1),
    );
}

fn settings_appearance(d2d: &D2dRenderer, cfg: &AppConfig, b: Rect, hits: &mut UiHitMap) {
    let styles = [
        NotchStyle::TopEdge,
        NotchStyle::FloatingPill,
        NotchStyle::Minimal,
    ];
    let si = styles.iter().position(|s| *s == cfg.style).unwrap_or(0);
    let top = Rect::new(b.x, b.y, b.w, 56.0 * 10.0);
    glass(d2d, top, 18.0, 1.0);
    let r1 = Rect::new(top.x, top.y, top.w, 56.0);
    choice_row(
        d2d,
        hits,
        r1,
        "Style",
        "Shape and position of the island",
        230.0,
        &["Notch", "Pill", "Minimal"],
        si,
        |i| UiAction::SetStyle(styles[i]),
    );
    let r2 = Rect::new(top.x, top.y + 56.0, top.w, 56.0);
    row_divider(d2d, r2);
    choice_row(
        d2d,
        hits,
        r2,
        "Idle ring",
        "Progress dial beside the clock when idle",
        230.0,
        &["Water", "Tasks", "Off"],
        cfg.status_ring.min(2) as usize,
        |i| UiAction::SetStatusRing(i as u8),
    );
    let r3 = Rect::new(top.x, top.y + 112.0, top.w, 56.0);
    row_divider(d2d, r3);
    choice_row(
        d2d,
        hits,
        r3,
        "Accent colour",
        "Auto follows the album art",
        330.0,
        &["Auto", "Blue", "Violet", "Rose", "Green", "Amber"],
        cfg.accent_theme.min(5) as usize,
        |i| UiAction::SetAccentTheme(i as u8),
    );
    let r4 = Rect::new(top.x, top.y + 168.0, top.w, 56.0);
    row_divider(d2d, r4);
    choice_row(
        d2d,
        hits,
        r4,
        "Island size",
        "Scales the whole island",
        230.0,
        &["Compact", "Regular", "Large"],
        cfg.ui_size.min(2) as usize,
        |i| UiAction::SetUiSize(i as u8),
    );
    let r5 = Rect::new(top.x, top.y + 224.0, top.w, 56.0);
    row_divider(d2d, r5);
    choice_row(
        d2d,
        hits,
        r5,
        "Lyric text size",
        "Collapsed ticker and lyrics drawer",
        230.0,
        &["Small", "Regular", "Large"],
        cfg.lyric_size.min(2) as usize,
        |i| UiAction::SetLyricSize(i as u8),
    );
    let r6 = Rect::new(top.x, top.y + 280.0, top.w, 56.0);
    row_divider(d2d, r6);
    choice_row(
        d2d,
        hits,
        r6,
        "Corner roundness",
        "How rounded the island's corners are",
        230.0,
        &["Sharp", "Default", "Round"],
        cfg.roundness.min(2) as usize,
        |i| UiAction::SetRoundness(i as u8),
    );
    let r7 = Rect::new(top.x, top.y + 336.0, top.w, 56.0);
    row_divider(d2d, r7);
    choice_row(
        d2d,
        hits,
        r7,
        "Position",
        "Where the island sits along the top edge",
        230.0,
        &["Centre", "Left", "Right"],
        cfg.h_position.min(2) as usize,
        |i| UiAction::SetHPosition(i as u8),
    );
    let r8 = Rect::new(top.x, top.y + 392.0, top.w, 56.0);
    row_divider(d2d, r8);
    choice_row(
        d2d,
        hits,
        r8,
        "Theme",
        "Dark, light, or follow Windows",
        230.0,
        &["Dark", "Light", "Auto"],
        cfg.theme.min(2) as usize,
        |i| UiAction::SetTheme(i as u8),
    );
    let r9 = Rect::new(top.x, top.y + 448.0, top.w, 56.0);
    row_divider(d2d, r9);
    choice_row(
        d2d,
        hits,
        r9,
        "Language",
        "Interface language",
        330.0,
        &crate::i18n::LANG_CODES,
        cfg.language.min(7) as usize,
        |i| UiAction::SetLanguage(i as u8),
    );
    let r10 = Rect::new(top.x, top.y + 504.0, top.w, 56.0);
    row_divider(d2d, r10);
    choice_row(
        d2d,
        hits,
        r10,
        "Lyrics script",
        "Romanize Japanese kana and Korean (next song)",
        230.0,
        &["Original", "Romanized"],
        cfg.romanize_lyrics as usize,
        |i| UiAction::SetRomanize(i as u8),
    );

    let mut y = top.y + top.h;
    let rows_h = toggle_card(
        d2d,
        hits,
        b.x,
        y + 10.0,
        b.w,
        &[
            (
                "Mascot eyes",
                "Show the animated eyes on the island",
                cfg.mascot_enabled,
                UiAction::ToggleMascot,
            ),
            (
                "Discord controls on Home",
                "Mute and deafen buttons on the Home tab",
                cfg.home_discord,
                UiAction::ToggleHomeDiscord,
            ),
        ],
    );
    y += 10.0 + rows_h + 16.0;

    section_label(d2d, b.x, y, b.w, "HEADER TABS  ·  HOME IS ALWAYS ON");
    y += 20.0;
    let tabs: Vec<(usize, ExpandedTab)> = ExpandedTab::ALL
        .iter()
        .copied()
        .enumerate()
        .skip(1)
        .collect();
    chip_card(
        d2d,
        hits,
        Rect::new(b.x, y, b.w, 52.0),
        &tabs.iter().map(|(_, t)| t.label()).collect::<Vec<_>>(),
        |k| cfg.hidden_tabs & (1 << tabs[k].0) == 0,
        |k| UiAction::ToggleTabVisible(tabs[k].0),
    );
    y += 52.0 + 14.0;

    section_label(d2d, b.x, y, b.w, "HOME SHOWS");
    y += 20.0;
    chip_card(
        d2d,
        hits,
        Rect::new(b.x, y, b.w, 52.0),
        &crate::config::HOME_ITEMS,
        |k| cfg.home_hidden & (1 << k) == 0,
        UiAction::ToggleHomeItem,
    );
}

/// A card holding one evenly spaced row of chips.
fn chip_card(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    r: Rect,
    labels: &[&str],
    on: impl Fn(usize) -> bool,
    action: impl Fn(usize) -> UiAction,
) {
    glass(d2d, r, 18.0, 1.0);
    let n = labels.len().max(1) as f32;
    let gap = 6.0;
    let cw = (r.w - 28.0 - gap * (n - 1.0)) / n;
    for (k, label) in labels.iter().enumerate() {
        let cr = Rect::new(r.x + 14.0 + k as f32 * (cw + gap), r.y + 12.0, cw, 28.0);
        chip(d2d, hits, cr, label, on(k), action(k));
    }
}

/// A linked-service card: coloured badge, name, status line and buttons, with a longer note below.
#[allow(clippy::too_many_arguments)]
fn integration_card(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    r: Rect,
    tint: D2D1_COLOR_F,
    name: &str,
    status: &str,
    status_col: D2D1_COLOR_F,
    note: &str,
    hint: Option<&str>,
    icon: impl Fn(&D2dRenderer, f32, f32, D2D1_COLOR_F),
    buttons: &[(&str, Btn, UiAction)],
) {
    card_tinted(d2d, r, tint, 0.16);
    let (bx, by) = (r.x + 18.0 + 20.0, r.y + 18.0 + 20.0);
    d2d.fill_glow(bx, by, 26.0, 26.0, with_alpha(tint, 0.25));
    d2d.fill_circle(bx, by, 20.0, with_alpha(tint, 0.28));
    icon(d2d, bx, by, lighten(tint, 0.35));
    d2d.draw_text(
        name,
        r.x + 70.0,
        r.y + 16.0,
        200.0,
        22.0,
        TEXT_PRIMARY,
        &d2d.font_semibold,
        0,
    );
    d2d.fill_circle(r.x + 76.0, r.y + 48.0, 3.5, status_col);
    d2d.draw_text(
        status,
        r.x + 86.0,
        r.y + 39.0,
        r.w - 86.0 - 210.0,
        18.0,
        status_col,
        &d2d.font_small,
        0,
    );
    let mut x = r.x + r.w - 18.0;
    for (label, kind, act) in buttons.iter().rev() {
        let bw = 96.0;
        x -= bw;
        button(
            d2d,
            hits,
            Rect::new(x, r.y + 20.0, bw, 32.0),
            label,
            *kind,
            *act,
        );
        x -= 8.0;
    }
    d2d.draw_text(
        note,
        r.x + 20.0,
        r.y + 70.0,
        r.w - 40.0,
        18.0,
        TEXT_SECONDARY,
        &d2d.font_small,
        0,
    );
    if let Some(h) = hint {
        d2d.draw_text(
            h,
            r.x + 20.0,
            r.y + 92.0,
            r.w - 40.0,
            16.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            0,
        );
    }
}

fn settings_integrations(d2d: &D2dRenderer, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    use crate::modules::discord::RpcStatus;
    use crate::modules::spotify::SpStatus;
    let card_h = 118.0;

    // Spotify
    let short = |e: &str| -> String { e.chars().take(40).collect() };
    let sp_btn;
    let (sp_status, sp_col, sp_hint): (String, D2D1_COLOR_F, Option<&str>) = match &data
        .spotify
        .status
    {
        SpStatus::Connected => {
            sp_btn = vec![("Unlink", Btn::Secondary, UiAction::SpotifyDisconnect)];
            ("Linked".into(), EMERALD, None)
        }
        SpStatus::Waiting => {
            sp_btn = vec![];
            ("Approve in your browser…".into(), AMBER, None)
        }
        SpStatus::NeedsSetup => {
            sp_btn = vec![("Connect", Btn::Tinted(EMERALD), UiAction::SpotifyConnect)];
            ("Not linked".into(), TEXT_MUTED, Some("One-time setup: create a free app on Spotify's dashboard, copy its Client ID, then press Connect."))
        }
        SpStatus::Error(e) => {
            sp_btn = vec![("Retry", Btn::Tinted(EMERALD), UiAction::SpotifyConnect)];
            (short(e), ROSE, Some("One-time setup: create a free app on Spotify's dashboard, copy its Client ID, then press Connect."))
        }
    };
    integration_card(
        d2d,
        hits,
        Rect::new(b.x, b.y, b.w, card_h),
        EMERALD,
        "Spotify",
        &sp_status,
        sp_col,
        "Moves Spotify's own volume slider from the Music and Home tabs.",
        sp_hint,
        |d, x, y, c| draw_icon_music(d, x, y, 9.0, c),
        &sp_btn,
    );

    // Discord
    let dc_btn;
    let (dc_status, dc_col, dc_hint): (String, D2D1_COLOR_F, Option<&str>) = match &data.discord.rpc
    {
        RpcStatus::Ready => {
            dc_btn = vec![("Unlink", Btn::Secondary, UiAction::DiscordUnlink)];
            ("Linked".into(), EMERALD, None)
        }
        RpcStatus::NeedsSetup => {
            dc_btn = vec![(
                "Connect",
                Btn::Tinted(DISCORD_BLURPLE),
                UiAction::DiscordSetup,
            )];
            ("Not linked".into(), TEXT_MUTED, Some("One-time setup: paste your Discord app's Client ID and Secret (see the README guide)."))
        }
        RpcStatus::Authorizing => {
            dc_btn = vec![];
            ("Click Authorize in Discord…".into(), AMBER, None)
        }
        RpcStatus::Offline => {
            dc_btn = vec![("Unlink", Btn::Secondary, UiAction::DiscordUnlink)];
            (
                if data.discord.discord_running {
                    "Connecting…".into()
                } else {
                    "Open Discord to link".into()
                },
                TEXT_MUTED,
                None,
            )
        }
        RpcStatus::Error(e) => {
            dc_btn = vec![(
                "Reset",
                Btn::Tinted(DISCORD_BLURPLE),
                UiAction::DiscordUnlink,
            )];
            (short(e), ROSE, None)
        }
    };
    integration_card(
        d2d,
        hits,
        Rect::new(b.x, b.y + card_h + 14.0, b.w, card_h),
        DISCORD_BLURPLE,
        "Discord",
        &dc_status,
        dc_col,
        "Mute, deafen, leave calls and set each person's volume.",
        dc_hint,
        |d, x, y, c| draw_icon_mic(d, x, y, 9.0, c, false),
        &dc_btn,
    );
    d2d.draw_text(
        "Both links stay on this PC. Islet talks to Spotify's web API and to Discord's local app.",
        b.x + 4.0,
        b.y + card_h * 2.0 + 30.0,
        b.w - 8.0,
        16.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
}

fn settings_about(
    d2d: &D2dRenderer,
    cfg: &AppConfig,
    data: &ShellData<'_>,
    b: Rect,
    hits: &mut UiHitMap,
) {
    use crate::modules::updater::{UpStatus, CURRENT};
    let top = Rect::new(b.x, b.y, b.w, 74.0);
    card_tinted(d2d, top, rgba(132, 118, 255, 1.0), 0.14);
    d2d.draw_text(
        &format!("Islet v{CURRENT}"),
        top.x + 20.0,
        top.y + 12.0,
        top.w - 220.0,
        24.0,
        TEXT_PRIMARY,
        &d2d.font_semibold,
        0,
    );
    let (msg, col) = match &data.update.status {
        UpStatus::Idle => (
            "Press Check now to look for a newer version".to_string(),
            TEXT_MUTED,
        ),
        UpStatus::Checking => ("Checking…".to_string(), TEXT_SECONDARY),
        UpStatus::UpToDate => ("You're up to date".to_string(), EMERALD),
        UpStatus::Available(v) => (format!("v{v} is available"), AMBER),
        UpStatus::Downloading => ("Downloading and verifying…".to_string(), AMBER),
        UpStatus::Error(e) => (e.chars().take(48).collect(), ROSE),
    };
    d2d.draw_text(
        &msg,
        top.x + 20.0,
        top.y + 38.0,
        top.w - 220.0,
        20.0,
        col,
        &d2d.font_small,
        0,
    );
    let btn = Rect::new(top.x + top.w - 18.0 - 150.0, top.cy() - 16.0, 150.0, 32.0);
    match &data.update.status {
        UpStatus::Available(_) => button(
            d2d,
            hits,
            btn,
            "Install & restart",
            Btn::Tinted(EMERALD),
            UiAction::UpdateInstall,
        ),
        UpStatus::Checking | UpStatus::Downloading => button(
            d2d,
            hits,
            btn,
            "Please wait…",
            Btn::Secondary,
            UiAction::ToggleExpand,
        ),
        _ => button(
            d2d,
            hits,
            btn,
            "Check now",
            Btn::Secondary,
            UiAction::UpdateCheck,
        ),
    }
    let h = toggle_card(
        d2d,
        hits,
        b.x,
        top.y + top.h + 10.0,
        b.w,
        &[(
            "Check automatically",
            "Looks for a new version shortly after start, then every 12 hours",
            cfg.auto_update,
            UiAction::ToggleAutoUpdate,
        )],
    );

    let y = top.y + top.h + 10.0 + h + 18.0;
    section_label(d2d, b.x, y, b.w, "ABOUT");
    let mut bx = b.x + b.w;
    for (w, label, act) in [
        (112.0, "Copy debug info", UiAction::CopyDebugInfo),
        (112.0, "Report a problem", UiAction::ReportProblem),
        (98.0, "Data folder", UiAction::OpenDataFolder),
        (66.0, "Logs", UiAction::OpenLogs),
    ] {
        bx -= w;
        button(
            d2d,
            hits,
            Rect::new(bx, y - 6.0, w, 26.0),
            label,
            Btn::Secondary,
            act,
        );
        bx -= 6.0;
    }
    let lines = [
        (
            "A lightweight Dynamic Island for Windows 10 and 11.",
            TEXT_PRIMARY,
        ),
        (
            "Pure Rust with Direct2D and DirectWrite. No Electron, no web views.",
            TEXT_SECONDARY,
        ),
        ("Made with AI assistance (Claude).", TEXT_SECONDARY),
        (
            "Settings and data live in %LOCALAPPDATA%\\Islet.",
            TEXT_MUTED,
        ),
    ];
    let r = Rect::new(b.x, y + 22.0, b.w, 26.0 * lines.len() as f32 + 20.0);
    glass(d2d, r, 18.0, 1.0);
    for (i, (t, c)) in lines.iter().enumerate() {
        d2d.draw_text(
            t,
            r.x + 20.0,
            r.y + 10.0 + i as f32 * 26.0,
            r.w - 40.0,
            26.0,
            *c,
            &d2d.font_small,
            0,
        );
    }
    button(
        d2d,
        hits,
        Rect::new(b.x, r.y + r.h + 12.0, 150.0, 28.0),
        "Reset settings",
        Btn::Secondary,
        UiAction::ResetSettings,
    );
    d2d.draw_text(
        "Restores every option to its default. Tasks, shelf and links are kept.",
        b.x + 162.0,
        r.y + r.h + 12.0,
        b.w - 162.0,
        28.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    let y2 = r.y + r.h + 52.0;
    button(
        d2d,
        hits,
        Rect::new(b.x, y2, 150.0, 28.0),
        "Export settings",
        Btn::Secondary,
        UiAction::ExportSettings,
    );
    button(
        d2d,
        hits,
        Rect::new(b.x + 160.0, y2, 150.0, 28.0),
        "Import settings",
        Btn::Secondary,
        UiAction::ImportSettings,
    );
    d2d.draw_text(
        "Desktop\\islet-settings.json, no tokens",
        b.x + 322.0,
        y2,
        b.w - 322.0,
        28.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
}

#[cfg(test)]
mod percent_tests {
    use super::leading_percent;

    #[test]
    fn parses_leading_percent() {
        assert_eq!(leading_percent("40% · Export"), Some(0.4));
        assert_eq!(leading_percent("100%"), Some(1.0));
        assert_eq!(leading_percent("250%"), Some(1.0));
        assert_eq!(leading_percent("Saved to Downloads"), None);
        assert_eq!(leading_percent("%"), None);
    }
}

#[cfg(test)]
mod speaker_tests {
    use super::*;
    use crate::modules::discord::{RpcStatus, VoiceUser};

    fn state(n: usize, talking: &[usize]) -> DiscordVoiceState {
        DiscordVoiceState {
            rpc: RpcStatus::Ready,
            channel: Some("vc".into()),
            users: (0..n)
                .map(|i| VoiceUser { id: i.to_string(), name: format!("u{i}"), speaking: talking.contains(&i), ..Default::default() })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn modes_and_cap() {
        let mut cfg = AppConfig::default();
        cfg.speaker_mode = 0;
        assert_eq!(speaker_slots(&cfg, &state(5, &[1])), 0);
        cfg.speaker_mode = 1;
        assert_eq!(speaker_slots(&cfg, &state(5, &[])), 0);
        assert_eq!(speaker_slots(&cfg, &state(5, &[1, 2])), 2);
        cfg.speaker_max = 3;
        let st = state(8, &[0, 1, 2, 3, 4]);
        let (v, extra) = speaker_list(&cfg, &st);
        assert_eq!((v.len(), extra), (2, 3)); // 2 avatars + "+3" chip = 3 slots
        cfg.speaker_mode = 2;
        let st = state(4, &[3]);
        let (v, extra) = speaker_list(&cfg, &st);
        assert_eq!(v[0].0.id, "3"); // talker first
        assert_eq!((v.len(), extra), (2, 2));
    }
}
