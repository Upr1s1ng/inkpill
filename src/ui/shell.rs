//! Island rendering: collapsed live activities, peeks/HUDs and the expanded panel.

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

use crate::config::{AppConfig, Flag, IslandStyle, Pick};
use crate::modules::activity::{Activity, ActivityKind, Live, LiveInfo, Stage};
use crate::modules::audio::AppAudioSession;
use crate::modules::brightness::BrightnessState;
use crate::modules::clipboard::ClipEntry;
use crate::modules::command::{CmdKind, Command};
use crate::modules::devices::NetKind;
use crate::modules::discord::DiscordVoiceState;
use crate::modules::lyrics::{active_line_index, LyricsResult};
use crate::modules::media::MediaSnapshot;
use crate::modules::privacy::SensorUse;
use crate::modules::quick::SoundView;
use crate::modules::shelf::ShelfItem;
use crate::modules::shortcuts::AppShortcut;
use crate::modules::stopwatch::{format_centis, format_clock, Stopwatch};
use crate::modules::system_events::PowerInfo;
use crate::modules::tasks::{TaskFilter, TaskItem};
use crate::modules::timer::{live_timer, TimerState};
use crate::modules::water::WaterState;
use crate::os::d2d::{Bitmap, D2dRenderer, TextFormat};
use crate::state::{ExpandedTab, FocusMode, MascotMood, IslandState, IslandStateMachine, PeekKind};
use crate::ui::icons::*;
use crate::ui::theme::*;
use crate::util::{fmt_duration, local_now, long_date};

mod agent_card;
mod alerts;
mod big_lyrics;
mod collapsed;
mod question_card;
mod setup;
mod ticker;
mod home;
mod music;
mod tasks;
mod focus;
mod water;
mod shelf;
mod controls;
mod discord;
mod settings;
pub use agent_card::{agent_color, agent_dot_w, agent_live_width, ask_rows, ask_size, ASK_ROWS};
use agent_card::*;
pub use alerts::toast_text;
use alerts::*;
pub use big_lyrics::draw_big_lyrics;
pub use collapsed::{draw_game_bar, lyric_ticker_active, slots_width, talkers, BUBBLE};
use collapsed::*;
pub use ticker::{draw_line_alone, fit_text, slide_at, sung_rows, wrap_lyric, SungRow, SLIDE, UNSUNG};
use ticker::*;
use home::*;
pub use music::drop_pictures;
use music::*;
use tasks::*;
use focus::*;
use water::*;
use shelf::*;
use controls::*;
use discord::*;
pub use home::FIND_ROW;
pub use question_card::{question_rows, question_size};
pub use settings::{draw_settings_window, settings_index, SETTINGS_H, SETTINGS_PAGE_COUNT, SETTINGS_W};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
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
    SetStyle(IslandStyle),
    /// What the slot being edited in Settings shows (index into `Slot::ALL`), and which one that is.
    SetSlot(u8),
    EditSlot(u8),
    /// Click on the bubble: it trades places with the island.
    SwapActivity,
    /// Opens a list of apps in Notepad (see `util::APP_LISTS`).
    EditAppList(u8),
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
    /// What the Spotify drawer lists.
    SpView(crate::modules::spotify::SpView),
    /// Play row n of "recently played" / move playback to device n.
    SpTrack(usize),
    SpDevice(usize),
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
    FocusInput(u8), // 0 = search, 1 = task input, 2 = shortcut input, 3 = clipboard search
    SubmitSearch,
    DiscordMute,
    DiscordDeafen,
    DiscordLeave,
    /// Shifts the lyric timing by this many milliseconds.
    LyricSync(i32),
    LyricNext,
    /// Full-screen lyrics.
    LyricsBig,
    /// Jump by this many seconds (podcasts and long mixes).
    MediaSkip(i32),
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
    /// Settings: press new keys for a shortcut (index into `hotkeys::ACTIONS`).
    RecordHotkey(u8),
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
    PinClip(usize),
    ClearClips,
    WaterAdd(u32),
    WaterUndo,
    WaterResetDay,
    WaterSnooze(u32),
    ToggleOpenClick,
    ToggleStepAside,
    SetStatusRing(u8),
    SetAccentTheme(u8),
    /// Go to a step of the setup (1-3); 0 ends it.
    Setup(u8),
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
    ToggleFlag(Flag),
    SetPick(Pick, u8),
    /// Mirrored notifications by id: open its app, never mirror that app again, copy the one-time
    /// code in it, take it off the list.
    ToastOpen(u32),
    ToastMute(u32),
    CopyCode(u32),
    ToastForget(u32),
    ToastsClear,
    /// Windows' own notification settings.
    WindowsAlerts,
    /// Switches Wi-Fi (true) or Bluetooth (false).
    ToggleRadio(bool),
    MicMute,
    DarkMode,
    /// What the lower card of the Controls tab lists.
    QuickView(SoundView),
    /// Row n of the outputs / microphones becomes the one Windows uses.
    UseOutput(u8),
    UseMic(u8),
    /// Keep the PC awake for this many minutes (0 = until switched off).
    KeepAwake(u32),
    AwakeOff,
    /// Moves a Home card (index into `HOME_CARDS`) one place up.
    RaiseHomeCard(u8),
    /// Opens Home with "set city " typed, ready for a name.
    PromptCity,
    /// Puts the start of a command in the search box (index into `command::HINTS`).
    FillSearch(u8),
    /// Opens Home with "set accent #" typed.
    PromptAccent,
    /// Restores the defaults of one Settings page.
    ResetPage(u8),
    /// Search result: page and scroll offset of a setting.
    SettingsGoto(u8, u16),
    OpenChangelog,
    /// Allow (true) or deny the permission request with this number.
    AgentAnswer(u32, bool),
    /// A button of a script's question.
    AnswerQuestion(u32, u8),
    /// Brings the agent's own window forward.
    AgentOpen,
    /// Shows what connecting an agent (or, with true, its limits) would write.
    AgentPreview(crate::modules::agents::Agent, bool),
    AgentConnect,
    AgentCancel,
    AgentDisconnect(crate::modules::agents::Agent, bool),
    /// The actions of a file on the shelf, and back to the list.
    ShelfMenu(usize),
    ShelfBack,
    ShelfDo(crate::modules::file_actions::Action),
    ShelfZipAll,
    /// Puts the open file, or all of them, on a page for the phone.
    PhoneStart,
    PhoneStop,
    /// A row of the search list, or the folder it is in.
    Found(u8),
    FoundFolder(u8),
    /// Opens the meeting link of a calendar event (`Event::join`).
    JoinEvent(u64),
    /// Settings, at the calendar card.
    CalendarSetup,
    /// Takes the calendar link from the clipboard.
    CalendarPaste,
    CalendarRefresh,
    CalendarRemove,
}

/// Something the keyboard can land on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NavItem {
    Act(UiAction),
    Slider(u8, u32),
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
    QuietFrom,
    QuietTo,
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

/// The parts of the closed island that move while music plays: its text and the bars.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moving {
    pub text: Rect,
    pub max_w: f32,
    /// Left edge of the first bar and the middle of all.
    pub bars: (f32, f32),
}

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
    /// The pointer has rested: show the name of the icon under it.
    pub tip_on: bool,
    /// Keyboard focus: index into `nav_items`.
    pub nav: Option<usize>,
    /// Width the slots of the closed island asked for when they were last drawn.
    pub rest_w: f32,
    /// Where the closed island's music has its moving parts, when it was drawn without them.
    pub moving: Option<Moving>,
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
        self.moving = None;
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

    /// Everything the keyboard can reach, in reading order.
    pub fn nav_items(&self) -> Vec<(Rect, NavItem)> {
        let mut v: Vec<(Rect, NavItem)> = Vec::new();
        for (r, a) in self.buttons.iter().chain(&self.priority) {
            let item = NavItem::Act(*a);
            if *a != UiAction::ToggleExpand && !v.iter().any(|(_, i)| *i == item) {
                v.push((*r, item));
            }
        }
        v.extend(self.sliders.iter().map(|(r, k, id)| (*r, NavItem::Slider(*k, *id))));
        // Controls whose centres sit within half a row of each other count as one row.
        v.sort_by_key(|(r, _)| ((r.cy() / 18.0) as i32, r.x as i32));
        v
    }

    /// Spoken name of the focused control.
    pub fn nav_label(&self) -> Option<String> {
        Some(match self.nav_items().get(self.nav?)?.1 {
            NavItem::Act(a) => tooltip(a).map(str::to_string).unwrap_or_else(|| spoken(&format!("{a:?}"))),
            NavItem::Slider(k, _) => match k {
                SLIDER_SEEK => "Song position",
                SLIDER_BRIGHTNESS => "Brightness",
                SLIDER_DC_IN => "Microphone volume",
                _ => "Volume",
            }
            .to_string(),
        })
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
                        .chain(&self.priority)
                        .any(|(r, a)| r.contains(x, y) && *a != UiAction::ToggleExpand)
            }
            None => false,
        }
    }
}

/// "MediaTogglePlay" -> "Media toggle play"; anything after the variant name is dropped.
fn spoken(debug: &str) -> String {
    let name: String = debug.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if i > 0 && c.is_ascii_uppercase() {
            out.push(' ');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Ring around the control that has keyboard focus.
fn draw_nav(d2d: &D2dRenderer, hits: &UiHitMap) {
    if let Some((r, _)) = hits.nav.and_then(|i| hits.nav_items().get(i).copied()) {
        let rad = (r.h * 0.5 + 2.0).min(14.0);
        d2d.draw_round_rect(r.x - 2.0, r.y - 2.0, r.w + 4.0, r.h + 4.0, rad, TEXT_PRIMARY, 2.0);
    }
}

/// Shuffle and repeat (0 off, 1 list, 2 this song) to show buttons for: what the player offers to
/// Windows, else what the Spotify link knows.
fn play_modes(m: &MediaSnapshot, spotify: Option<&crate::modules::spotify::SpotifyState>) -> (Option<bool>, Option<u8>) {
    (m.shuffle.or(spotify.map(|s| s.shuffle)), m.repeat.or(spotify.map(|s| s.repeat)))
}

#[cfg(test)]
mod play_mode_tests {
    use super::*;

    #[test]
    fn shuffle_and_repeat_do_not_need_the_spotify_link() {
        let sp = crate::modules::spotify::SpotifyState { shuffle: true, repeat: 2, ..Default::default() };
        let plain = MediaSnapshot::default();
        assert_eq!(play_modes(&plain, None), (None, None));
        assert_eq!(play_modes(&plain, Some(&sp)), (Some(true), Some(2)));
        let offers = MediaSnapshot { shuffle: Some(false), repeat: Some(1), ..Default::default() };
        assert_eq!(play_modes(&offers, None), (Some(false), Some(1)));
        assert_eq!(play_modes(&offers, Some(&sp)), (Some(false), Some(1)));
    }
}

pub struct ShellData<'a> {
    pub live: &'a LiveInfo,
    /// Who has the closed island and who the bubble.
    pub stage: Stage,
    /// Monotonic seconds, drives ambient animation (EQ bars, pulses).
    pub anim_t: f32,
    /// Strength of the glow (0..1) for a picture of the closed island without its text and bars,
    /// which are then put on top without drawing all of it again.
    pub still: Option<f32>,
    pub media: &'a MediaSnapshot,
    pub art: Option<&'a Bitmap>,
    /// Thumbnail of the last image copied to the clipboard.
    pub shot: Option<&'a Bitmap>,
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
    pub prev_art: Option<&'a Bitmap>,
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
    pub clip_find: &'a str,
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
    /// Connected Bluetooth devices.
    pub bt_devices: &'a [crate::modules::bluetooth::BtDevice],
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
        ExpandedTab::Discord => cfg.expanded_height + 64.0,
        ExpandedTab::HUD => cfg.expanded_height + 46.0,
        ExpandedTab::Today => 116.0 + home_body_h(cfg),
        _ => cfg.expanded_height,
    }
}

/// Header, gap and margins of the open island, around the tab itself.
const AROUND: f32 = 10.0 + 34.0 + 12.0 + 14.0;

/// What the tabs with lists have to show right now.
pub struct Lists<'a> {
    pub live: &'a LiveInfo,
    pub tasks: usize,
    pub files: usize,
    pub clips: usize,
    pub apps: usize,
    pub bluetooth: usize,
}

/// Height of the open island on a tab that is as tall as its list; `None` for the others.
pub fn list_height(cfg: &AppConfig, tab: ExpandedTab, l: &Lists<'_>) -> Option<f32> {
    let rows = |n: usize, least: usize, most: usize| n.clamp(least, most) as f32;
    let body = match tab {
        ExpandedTab::Tasks => 80.0 + 34.0 * rows(l.tasks, 2, 8),
        // A file's actions and the code for the phone need the room.
        ExpandedTab::Shelf if l.live.phone.is_some() || l.live.shelf_menu.is_some() => return Some(cfg.expanded_height),
        ExpandedTab::Shelf => {
            let note = if l.live.shelf_note.is_empty() { 0.0 } else { 32.0 };
            46.0 + 32.0 * rows(l.files.max(l.clips), 4, 8) + note
        }
        ExpandedTab::HUD => {
            let q = &l.live.quick;
            let list = match q.view {
                SoundView::Awake => 108.0,
                SoundView::Apps => 58.0 + 32.0 * rows(l.apps, 2, 5),
                SoundView::Output => 58.0 + 32.0 * rows(q.outputs.len(), 2, 5),
                SoundView::Mic => 58.0 + 32.0 * rows(q.mics.len(), 2, 5),
            };
            102.0 + if l.bluetooth > 0 { 46.0 } else { 0.0 } + list
        }
        _ => return None,
    };
    Some(AROUND + body)
}

/// Height of the Home card area (below search row) that fits exactly what is switched on.
fn home_body_h(cfg: &AppConfig) -> f32 {
    let show = |i: usize| cfg.home_hidden & (1 << i) == 0;
    let parts = home_cards(cfg);
    let mut right: f32 =
        parts.iter().map(|c| HOME_CARD_H[*c]).sum::<f32>() + 8.0 * (parts.len().max(1) as f32 - 1.0);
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
    fmt: &TextFormat,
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
pub fn lighten(c: D2D1_COLOR_F, amt: f32) -> D2D1_COLOR_F {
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
fn level_color(pct: u8) -> D2D1_COLOR_F {
    if pct <= crate::modules::bluetooth::LOW { ROSE } else { EMERALD }
}

/// A battery level as a ring.
fn level_ring(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, stroke: f32, pct: u8) {
    d2d.draw_arc_ring(cx, cy, r, 0.0, 360.0, TRACK_BG, stroke);
    d2d.draw_arc_ring(cx, cy, r, -90.0, pct.min(100) as f32 * 3.6, level_color(pct), stroke);
}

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
/// Weakest glow behind the music on the closed island; the strongest is 1.
pub const BREATH_LOW: f32 = 0.6;

/// How strong that glow is right now.
pub fn breath(t: f32) -> f32 {
    0.8 + 0.2 * (t * 1.5).sin()
}

pub fn bar_height(i: usize, n: usize, max_h: f32, t: f32, playing: bool) -> f32 {
    let fi = i as f32;
    if !playing {
        max_h * 0.16
    } else if let Some(v) = crate::modules::spectrum::level(i, n) {
        (0.12 + 0.88 * v) * max_h
    } else {
        let a = (t * 6.1 + fi * 1.9).sin() * 0.5 + 0.5;
        let b = (t * 3.7 + fi * 2.3).sin() * 0.5 + 0.5;
        let c = (t * 9.3 + fi * 0.7).sin() * 0.5 + 0.5;
        (0.2 + 0.8 * (a * 0.45 + b * 0.35 + c * 0.2)) * max_h
    }
}

/// The bars of the closed island: how many, their width, the gap, and how tall they get.
pub const BARS: (usize, f32, f32, f32) = (5, 2.8, 2.2, 14.0);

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
        let h = bar_height(i, n, max_h, t, playing);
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
        d2d.fill_round_rect_diag(r.x, r.y, r.w, r.h, rad, with_alpha(acc, 0.55), with_alpha(VIOLET, 0.35));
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
        ExpandedTab::Alerts => rgba(120, 170, 255, 1.0),
    }
}

/// Tint at the (fractional) position of the header highlight, so colour glides between tabs.
fn panel_tint(sm: &IslandStateMachine, data: &ShellData<'_>) -> D2D1_COLOR_F {
    if sm.active_tab == ExpandedTab::Alerts {
        return tab_tint(ExpandedTab::Alerts, data);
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
    sm: &IslandStateMachine,
    cfg: &AppConfig,
    data: &ShellData<'_>,
    canvas_w: f32,
    hits: &mut UiHitMap,
) {
    hits.clear();
    if sm.state == IslandState::Hidden {
        return;
    }

    let w = sm.width.value;
    let h = sm.height.value;
    let x = (canvas_w - w) * 0.5;
    let y = sm.top_offset.value;
    let r = sm.corner_radius.value * crate::state::radius_scale();

    // Minimal style and a hidden island that left its line: a thin bezel bar with a status dot.
    if (cfg.style == IslandStyle::Minimal || sm.is_line(cfg))
        && sm.state == IslandState::Collapsed
        && h < cfg.collapsed_height * 0.7
    {
        d2d.draw_top_edge_island(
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
        let dot = match data.stage.main {
            Some(Live::Timer) => SKY,
            Some(Live::Stopwatch) => AMBER,
            Some(Live::Music) => data.accent(),
            Some(Live::Job) => VIOLET,
            Some(Live::Meeting) => AMBER,
            Some(Live::Agent) => data.live.agents.summary.as_ref().map_or(AMBER, |s| agent_color(s.show)),
            Some(_) => EMERALD,
            None if data.discord.in_voice() => EMERALD,
            None if data.live.agents.summary.is_some() => data.live.agents.summary.as_ref().map_or(AMBER, |s| agent_color(s.show)),
            None if data.live.quick.awake.is_some() => AMBER,
            None => rgba(255, 255, 255, 0.0),
        };
        if dot.a > 0.0 {
            d2d.fill_circle(x + w * 0.5, y + h * 0.5, 2.0_f32.min(h * 0.32), dot);
        }
        hits.push(
            Rect::new(x - 6.0, y, w + 12.0, h + 6.0),
            if data.stage.main == Some(Live::Agent) { UiAction::AgentOpen } else { UiAction::ToggleExpand },
        );
        return;
    }

    let alpha = [1.0, 0.86, 0.70][cfg.pick(Pick::Opacity).min(2) as usize];
    let contrast = crate::state::HIGH_CONTRAST.load(std::sync::atomic::Ordering::Relaxed);
    let bg = |c: D2D1_COLOR_F| if contrast { c } else { with_alpha(c, c.a * alpha) };
    let ch = cfg.collapsed_height;
    let exp_p = ease((h - ch) / (sm.expanded_h - ch).max(1.0));
    let tint = panel_tint(sm, data);
    // Live music: the island's edge picks up the cover colour.
    let live_music = data.media.has_track() && data.media.is_playing;
    let edge = if contrast {
        rgba(255, 255, 255, 0.9)
    } else if exp_p > 0.02 {
        mix(rgba(255, 255, 255, 0.06), with_alpha(tint, 0.34), exp_p)
    } else if live_music {
        with_alpha(data.accent(), 0.30)
    } else {
        rgba(255, 255, 255, 0.07)
    };
    match cfg.style {
        IslandStyle::FloatingPill => {
            d2d.fill_round_rect_v(x, y, w, h, r.min(h * 0.5), bg(BG_TOP), bg(BG_BOTTOM));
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
            d2d.draw_top_edge_island(x, y, w, h, r, ear, bg(BG_TOP), bg(BG_BOTTOM), edge);
            let outline = (x, y, w, h, r, ear);
            if exp_p > 0.02 {
                // Aurora: tab-tinted light pooling bottom-left, a violet wash top-right.
                d2d.glow_in_edge(
                    outline,
                    (x + w * 0.14, y + h * 1.02, w * 0.62, h * 1.0),
                    with_alpha(tint, 0.30 * exp_p),
                );
                d2d.glow_in_edge(
                    outline,
                    (x + w * 0.94, y + h * 0.0, w * 0.46, h * 0.75),
                    with_alpha(mix(tint, VIOLET, 0.65), 0.15 * exp_p),
                );
            } else if live_music && cfg.on(Flag::Glow) {
                // Breathes slowly unless Windows animations are off.
                let still = crate::state::REDUCED_MOTION.load(std::sync::atomic::Ordering::Relaxed);
                let breath = data.still.unwrap_or_else(|| if still { 1.0 } else { breath(data.anim_t) });
                d2d.glow_in_edge(
                    outline,
                    (x + 26.0, y + h * 0.5, w * 0.55, h * 1.6),
                    with_alpha(data.accent(), 0.24 * breath),
                );
            }
        }
    }

    d2d.push_clip(x, y, w, h);
    match sm.state {
        IslandState::Peek => {
            let target_h = if sm.peek.as_ref().map(|p| p.kind.is_hud()).unwrap_or(false) {
                ch + 8.0
            } else {
                sm.height.target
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
                let agent_w = agent_dot_w(data.live, &data.stage);
                let awake_w = awake_mark_w(data.live);
                let dot_w = agent_w
                    + awake_w
                    + if dots > 0 {
                        6.0 + 9.0 * dots as f32
                    } else {
                        0.0
                    };
                // A two-row lyric makes the island 16 DIP taller; the content box must follow it
                // or the text sits against the top edge.
                let cap = ch + if sm.live_tall { 20.0 } else { 4.0 };
                draw_collapsed(d2d, sm, cfg, data, x, y, w - dot_w, h.min(cap), hits);
                if agent_w > 0.0 {
                    draw_agent_dot(d2d, data, x + w - dot_w + agent_w - 6.0, y + h.min(cap) * 0.5);
                }
                if awake_w > 0.0 {
                    draw_icon_cup(d2d, x + w - dot_w + agent_w + awake_w - 14.0, y + h.min(cap) * 0.5, 5.6, AMBER);
                }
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
    if hits.tip_on && sm.state == IslandState::Expanded {
        draw_tooltip(d2d, sm, hits, Rect::new(x, y, w, h));
    }
    if sm.state == IslandState::Expanded {
        draw_nav(d2d, hits);
    }
    d2d.pop_clip();

    // Muted / deafened badge just left of the island (not while the panel is open).
    if voice_badge_visible(cfg, data.discord)
        && sm.state != IslandState::Expanded
        && sm.state != IslandState::Hidden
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

    // The second activity, then who is talking in the call, right of the island.
    if sm.state != IslandState::Expanded && sm.state != IslandState::Hidden {
        let (p, cy) = (sm.bubble.value, y + cfg.collapsed_height * 0.5);
        if p > 0.02 {
            draw_bubble(d2d, data, x + w, cy, p, hits);
        }
        draw_speakers(d2d, cfg, data.discord, x + w + BUBBLE * p, cy);
    }
}

/// Room the "kept awake" cup takes at the right end of the closed island.
pub fn awake_mark_w(live: &LiveInfo) -> f32 {
    if live.quick.awake.is_some() { 16.0 } else { 0.0 }
}

/// Name shown for buttons that are only an icon.
fn tooltip(act: UiAction) -> Option<&'static str> {
    Some(match act {
        UiAction::SelectTab(ExpandedTab::Settings) => "Settings",
        UiAction::SelectTab(t) => t.label(),
        UiAction::TogglePin => "Keep open",
        UiAction::Collapse => "Close",
        UiAction::SpShuffle => "Shuffle",
        UiAction::SpRepeat => "Repeat",
        UiAction::SpLike => "Like",
        UiAction::SpLists => "Playlists",
        UiAction::SpPin(_) | UiAction::PinClip(_) => "Pin",
        UiAction::LyricsBig => "Full-screen lyrics",
        UiAction::MediaSkip(s) => if s < 0 { "Back 15 seconds" } else { "Forward 30 seconds" },
        UiAction::SpAdd(_) => "Add this song",
        UiAction::MediaToggleLyrics => "Lyrics",
        UiAction::MediaCycleSource => "Switch player",
        UiAction::ToggleSourceMute | UiAction::ToggleMasterMute | UiAction::ToggleAppMute(_) => "Mute",
        UiAction::RevealShelfItem(_) | UiAction::FoundFolder(_) => "Show in folder",
        UiAction::ShelfMenu(_) => "Zip, convert, share…",
        UiAction::ShelfBack => "Back",
        UiAction::RemoveShelfItem(_) | UiAction::RemoveClip(_) | UiAction::RemoveShortcut(_) => "Remove",
        UiAction::DeleteTask(_) => "Delete",
        UiAction::TimerReset | UiAction::StopwatchReset => "Reset",
        UiAction::MediaTogglePlay => "Play or pause",
        UiAction::MediaNext => "Next",
        UiAction::MediaPrev => "Previous",
        UiAction::ToastMute(_) => "Never mirror this app",
        UiAction::ToastForget(_) => "Remove",
        UiAction::MicMute => "Mute the microphone",
        UiAction::DarkMode => "Dark mode",
        UiAction::AwakeOff => "Let the PC sleep again",
        _ => return None,
    })
}

/// The bubble naming the icon under a resting pointer; kept inside the panel.
fn draw_tooltip(d2d: &D2dRenderer, sm: &IslandStateMachine, hits: &UiHitMap, panel: Rect) {
    let Some((mx, my)) = hits.mouse else { return };
    let Some(text) = hits.hit_test(mx, my).and_then(tooltip) else {
        return;
    };
    // The active tab already shows its name.
    if text == sm.active_tab.label() && hits.header.is_some_and(|r| r.contains(mx, my)) {
        return;
    }
    let (tw, th) = (d2d.measure_text(text, &d2d.font_tiny) + 18.0, 22.0);
    let x = (mx - tw * 0.5).clamp(panel.x + 8.0, panel.x + panel.w - tw - 8.0);
    let below = my + 20.0;
    let y = if below + th > panel.y + panel.h - 6.0 {
        my - th - 10.0
    } else {
        below
    };
    d2d.fill_round_rect(x, y, tw, th, 8.0, rgba(34, 36, 48, 0.97));
    d2d.draw_round_rect(x, y, tw, th, 8.0, rgba(255, 255, 255, 0.14), 1.0);
    d2d.draw_text(text, x, y, tw, th, TEXT_PRIMARY, &d2d.font_tiny, 1);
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
// Peeks & HUDs
// ============================================================================

fn draw_peek(
    d2d: &D2dRenderer,
    sm: &IslandStateMachine,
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

    if let PeekKind::Ask(id) = p.kind {
        let r = Rect::new(x, y, w, sm.height.target);
        if let Some(a) = data.live.agents.ask.as_ref().filter(|a| a.id == id) {
            draw_ask(d2d, a, r, hits);
        } else if let Some(q) = data.live.question.as_ref().filter(|q| q.id == id) {
            // A click beside the buttons does nothing.
            hits.clear();
            question_card::draw_question(d2d, q, r, hits);
        }
        return;
    }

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
        PeekKind::Mic(muted) => {
            let (col, label) = if *muted { (ROSE, "Microphone muted") } else { (EMERALD, "Microphone on") };
            draw_icon_mic(d2d, x + 24.0, cy, 7.5, if *muted { TEXT_SECONDARY } else { col }, *muted);
            d2d.draw_text(label, x + 44.0, y, w - 70.0, h, TEXT_PRIMARY, &d2d.font_semibold, 0);
            d2d.fill_circle(x + w - 24.0, cy, 4.0, col);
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
        PeekKind::Bluetooth { connected: true, level: Some(pct) } | PeekKind::DeviceLow(pct) => {
            level_ring(d2d, lead.cx(), lead.cy(), 19.0, 3.0, *pct);
            draw_icon_bluetooth(d2d, lead.cx(), lead.cy(), 8.5, TEXT_PRIMARY);
            d2d.draw_text(&format!("{pct}%"), x + w - 78.0, y, 60.0, h, level_color(*pct), &d2d.font_title, 2);
            trailing_w = 78.0;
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
        PeekKind::Toast(id) => {
            hits.push(Rect::new(x, y, w, h), UiAction::SelectTab(ExpandedTab::Alerts));
            let t = data.live.toasts.get(*id);
            draw_app_logo(d2d, t.map_or("", |t| &t.app), t.map_or("", |t| &t.aumid), lead);
            if t.is_some_and(|t| t.code.is_some()) {
                button(d2d, hits, Rect::new(x + w - 98.0, cy - 14.0, 84.0, 28.0), "Copy code", Btn::Tinted(SKY), UiAction::CopyCode(*id));
            } else {
                icon_button(d2d, hits, x + w - 86.0, cy, 13.0, false, UiAction::ToastMute(*id), |d, x, y, c| {
                    draw_icon_speaker(d, x, y, 5.6, c, true)
                });
                button(d2d, hits, Rect::new(x + w - 66.0, cy - 14.0, 52.0, 28.0), "Open", Btn::Secondary, UiAction::ToastOpen(*id));
            }
            trailing_w = TOAST_TRAIL;
        }
        PeekKind::Meeting { join, .. } if *join != 0 => {
            badge(d2d, lead, AMBER);
            draw_icon_today(d2d, lead.cx(), lead.cy(), 8.5, lighten(AMBER, 0.35));
            button(d2d, hits, Rect::new(x + w - 76.0, cy - 14.0, 62.0, 28.0), "Join", Btn::Tinted(AMBER), UiAction::JoinEvent(*join));
            trailing_w = 86.0;
        }
        PeekKind::Download => {
            badge(d2d, lead, EMERALD);
            draw_icon_download(d2d, lead.cx(), lead.cy(), 8.5, EMERALD);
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
                    PeekKind::Timer | PeekKind::TimerStarted => (SKY, draw_icon_timer_dial),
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
                    PeekKind::Bluetooth { connected: true, .. } => (SKY, draw_icon_bluetooth),
                    PeekKind::Bluetooth { .. } => (TEXT_SECONDARY, draw_icon_bluetooth),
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
                    PeekKind::Meeting { .. } => (AMBER, draw_icon_today),
                    PeekKind::Copied => (EMERALD, draw_icon_check),
                    PeekKind::Notice => (ROSE, draw_icon_x),
                    _ => (SKY, draw_icon_widgets),
                };
            badge(d2d, lead, col);
            icon(d2d, lead.cx(), lead.cy(), 8.5, lighten(col, 0.35));
        }
    }
    // One dot per peek waiting behind this one.
    let n = sm.waiting();
    for i in 0..n {
        let dx = (i as f32 - (n as f32 - 1.0) * 0.5) * 7.0;
        d2d.fill_circle(x + w * 0.5 + dx, y + h - 5.0, 1.6, rgba(255, 255, 255, 0.45));
    }
    let tx = x + 66.0;
    let tw = w - 66.0 - trailing_w;
    let top = cy - 19.0 - 8.5 * p.subtitle.matches('\n').count() as f32;
    d2d.draw_text(
        &p.title,
        tx,
        top,
        tw,
        20.0,
        TEXT_PRIMARY,
        &d2d.font_bold,
        0,
    );
    for (i, line) in p.subtitle.lines().enumerate() {
        d2d.draw_text(line, tx, top + 20.0 + 17.0 * i as f32, tw, 18.0, TEXT_SECONDARY, &d2d.font_small, 0);
    }
}

// ============================================================================
// Expanded panel
// ============================================================================

fn tint_for_header(sm: &IslandStateMachine, data: &ShellData<'_>) -> D2D1_COLOR_F {
    panel_tint(sm, data)
}

fn draw_expanded(
    d2d: &D2dRenderer,
    sm: &IslandStateMachine,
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
    // The bell is there while notifications are mirrored.
    let bell = cfg.on(Flag::MirrorToasts);
    let track_w = iw - if bell { 146.0 } else { 112.0 };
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
    // Behind the bell no tab is the active one.
    let in_tabs = sm.active_tab != ExpandedTab::Alerts;
    let active_w = 104.0_f32;
    let inactive_w = if in_tabs { (track_w - 8.0 - active_w) / (n as f32 - 1.0) } else { (track_w - 8.0) / n as f32 };
    // Weight of each tab = how much the sliding highlight sits on it (two neighbours mid-slide).
    let weight = |i: usize| -> f32 { if in_tabs { (1.0 - (pos - i as f32).abs()).clamp(0.0, 1.0) } else { 0.0 } };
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
            ExpandedTab::Today => draw_icon_home(d2d, icx, icy, 7.0, col),
            ExpandedTab::Media => draw_icon_music(d2d, icx, icy, 7.0, col),
            ExpandedTab::Water => draw_icon_water(d2d, icx, icy, 7.0, col),
            ExpandedTab::Timer => draw_icon_timer_dial(d2d, icx, icy, 7.0, col),
            ExpandedTab::Tasks => draw_icon_tasks_list(d2d, icx, icy, 7.0, col),
            ExpandedTab::Shelf => draw_icon_shelf_folder(d2d, icx, icy, 7.0, col),
            ExpandedTab::HUD => draw_icon_sliders_hud(d2d, icx, icy, 7.0, col),
            ExpandedTab::Discord => draw_icon_headphones(d2d, icx, icy, 7.0, col, false),
            ExpandedTab::Settings => draw_icon_gear(d2d, icx, icy, 7.0, col),
            ExpandedTab::Alerts => draw_icon_bell(d2d, icx, icy, 7.0, col),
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
        false,
        UiAction::SelectTab(ExpandedTab::Settings),
        |d, cx, cy, c| draw_icon_gear(d, cx, cy, 5.8, c),
    );
    if bell {
        let cx = bx0 - 102.0;
        icon_button(d2d, hits, cx, by_btn, 14.0, !in_tabs, UiAction::SelectTab(ExpandedTab::Alerts), |d, cx, cy, c| draw_icon_bell(d, cx, cy, 6.6, c));
        if in_tabs && data.live.toasts.unseen {
            d2d.fill_circle(cx + 7.0, by_btn - 7.0, 3.2, rgba(8, 10, 18, 1.0));
            d2d.fill_circle(cx + 7.0, by_btn - 7.0, 2.6, SKY);
        }
    }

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
        ExpandedTab::Shelf => draw_shelf_tab(d2d, cfg, data, body, hits),
        ExpandedTab::HUD => draw_controls_tab(d2d, data, body, hits),
        ExpandedTab::Discord => draw_discord_tab(d2d, data, body, hits),
        ExpandedTab::Alerts => draw_alerts(d2d, data, body, hits),
        // Settings open in their own window; this tab is never selected.
        ExpandedTab::Settings => {}
    }
}

#[cfg(test)]
mod nav_tests {
    use super::*;

    #[test]
    fn items_come_in_reading_order_without_duplicates() {
        let mut h = UiHitMap::default();
        h.push(Rect::new(0.0, 0.0, 500.0, 200.0), UiAction::ToggleExpand);
        h.push(Rect::new(100.0, 60.0, 20.0, 20.0), UiAction::MediaNext);
        h.push(Rect::new(50.0, 61.0, 20.0, 20.0), UiAction::MediaPrev);
        h.push(Rect::new(50.0, 61.0, 20.0, 20.0), UiAction::MediaPrev);
        h.push_slider(Rect::new(0.0, 100.0, 90.0, 10.0), SLIDER_SEEK, 0);
        h.push(Rect::new(300.0, 10.0, 20.0, 20.0), UiAction::Collapse);
        let acts: Vec<NavItem> = h.nav_items().iter().map(|i| i.1).collect();
        assert_eq!(
            acts,
            [
                NavItem::Act(UiAction::Collapse),
                NavItem::Act(UiAction::MediaPrev),
                NavItem::Act(UiAction::MediaNext),
                NavItem::Slider(SLIDER_SEEK, 0)
            ]
        );
        h.nav = Some(0);
        assert_eq!(h.nav_label().unwrap(), "Close");
        assert_eq!(spoken("QuickTimer(300)"), "Quick timer");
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
        let mut cfg = AppConfig { speaker_mode: 0, ..Default::default() };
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
