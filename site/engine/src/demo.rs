//! What `src/os/window.rs` does in the app: feeds the interface with state and turns clicks, keys
//! and scrolling into actions. The PC behind it is made up. Kept close to the app's code on
//! purpose, so a change there is easy to repeat here.

use std::cell::RefCell;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::config::{AppConfig, IslandStyle};
use crate::covers;
use crate::modules::audio::SoundDevice;
use crate::modules::notifications::{History, Toast};
use crate::modules::quick::{Awake, Quick, SoundView};
use crate::modules::agents::{Agent, Ask, Show, Summary, ASK_GUARD};
use crate::modules::activity::{self, Activity, ActivityKind, Live, LiveInfo, Running, Stage};
use crate::modules::audio::AppAudioSession;
use crate::modules::brightness::BrightnessState;
use crate::modules::clipboard::ClipEntry;
use crate::modules::command::{self, CmdKind, Command};
use crate::modules::devices::NetKind;
use crate::modules::discord::{DiscordVoiceState, RpcStatus, VoiceUser};
use crate::modules::finder::{App, Do, FileHit, Sources};
use crate::modules::lyrics::{active_line_index, LrcLine, LyricsResult};
use crate::modules::media::{accent_color, ArtImage, MediaSnapshot};
use crate::modules::shelf::ShelfItem;
use crate::modules::shortcuts::AppShortcut;
use crate::modules::slots::Slot;
use crate::modules::spotify::{playlist_rows, Device, Playlist, QueueItem, SpStatus, SpView, SpotifyState};
use crate::modules::stopwatch::Stopwatch;
use crate::modules::sysstats::SysStats;
use crate::modules::system_events::PowerInfo;
use crate::modules::tasks::{TaskFilter, TaskManager};
use crate::modules::timer::TimerState;
use crate::modules::updater::UpdateState;
use crate::modules::water::WaterTracker;
use crate::modules::weather::Report;
use crate::os::d2d::{Bitmap, D2dRenderer};
use crate::state::{ExpandedTab, FocusMode, IslandState, IslandStateMachine, PeekKind};
use crate::ui::shell::{self, draw_shell, expanded_height_for, lyric_ticker_active, NavItem, ShellData, UiAction, UiHitMap};
use crate::ui::theme::rgba;

struct Song {
    title: &'static str,
    artist: &'static str,
    album: &'static str,
    cover: &'static str,
    secs: f64,
    /// Seconds between lines.
    pace: f64,
    lines: [&'static str; 8],
}

const SONGS: [Song; 3] = [
    Song {
        title: "Midnight City Lights",
        artist: "The Wanderers",
        album: "Neon Drive",
        cover: "night",
        secs: 214.0,
        pace: 4.8,
        lines: [
            "Driving through the city at night",
            "All the windows glowing gold",
            "Every light's a story waiting",
            "Every street a road we've known",
            "Hold on, the river's turning silver",
            "Hold on, we're nearly home",
            "One more bridge and one more corner",
            "One more song on the radio",
        ],
    },
    Song {
        title: "Slow Boat",
        artist: "Paper Harbour",
        album: "Low Water",
        cover: "boat",
        secs: 187.0,
        pace: 5.7,
        lines: [
            "Take the slow boat, take your time",
            "No one's waiting on the shore",
            "Let the lighthouse count the minutes",
            "We don't need them anymore",
            "Salt on every photograph",
            "Rope around an empty chair",
            "If the wind forgets to find us",
            "We were happy to be there",
        ],
    },
    Song {
        title: "Second Breakfast",
        artist: "The Good Neighbours",
        album: "Kitchen Light",
        cover: "toast",
        secs: 162.0,
        pace: 4.2,
        lines: [
            "Butter on the toast again",
            "Kettle's singing number ten",
            "If the morning goes too fast",
            "Have it over, make it last",
            "Marmalade on every sleeve",
            "Nobody has got to leave",
            "Pull the curtains, pour the tea",
            "Second breakfast, you and me",
        ],
    },
];

const LOOKAHEAD: f64 = 0.4;
const SWAP_SECS: f32 = 0.5;
const CODE: &str = "482913";
const ACCENT_SECS: f32 = 0.6;
const DEFAULT_ACCENT: (u8, u8, u8) = (77, 171, 255);
/// Room around the panel, as in the app's own window.
pub const PAD: f32 = 48.0;

enum GlideKind {
    Line { time: f64 },
    Timed { t0: Instant, dur: f32 },
}

struct Glide {
    from: f32,
    to: f32,
    kind: GlideKind,
}

struct Press {
    x: f32,
    y: f32,
    scrub: Option<f32>,
    done: bool,
}

/// `focused_input` while the keyboard drives the panel rather than a text box.
const NAV: u8 = 9;

pub struct Island {
    d2d: D2dRenderer,
    cfg: AppConfig,
    sm: IslandStateMachine,
    hits: UiHitMap,
    started: Instant,
    song: usize,
    media: MediaSnapshot,
    lyrics: LyricsResult,
    show_lyrics: bool,
    show_lists: bool,
    art: Option<Bitmap>,
    prev_art: Option<Bitmap>,
    prev_title: String,
    prev_artist: String,
    swap_t0: Option<Instant>,
    accent_from: (f32, f32, f32),
    accent_to: (f32, f32, f32),
    accent_t0: Instant,
    glide: Option<Glide>,
    ticker_idx: (Option<usize>, Option<usize>),
    swap_live: Option<(Live, Live)>,
    live: LiveInfo,
    timer: TimerState,
    quick: TimerState,
    stopwatch: Stopwatch,
    focus_mode: FocusMode,
    tasks: TaskManager,
    task_filter: TaskFilter,
    task_pop: Option<(u64, Instant)>,
    water: WaterTracker,
    sessions: Vec<AppAudioSession>,
    discord: DiscordVoiceState,
    spotify: SpotifyState,
    update: UpdateState,
    shortcuts: Vec<AppShortcut>,
    shelf: Vec<ShelfItem>,
    clips: Vec<ClipEntry>,
    text: [String; 4],
    focused: Option<u8>,
    master_vol: f32,
    master_muted: bool,
    brightness: BrightnessState,
    src_vol: (f32, bool),
    seek_preview: Option<f32>,
    drag: Option<(u8, u32)>,
    press: Option<Press>,
    rested: Instant,
    scroll: usize,
    scroll2: usize,
    sys: SysStats,
    sys_hist: std::collections::VecDeque<(f32, f32)>,
    bt_devices: Vec<crate::modules::bluetooth::BtDevice>,
    sampled: Instant,
    /// A download that runs, finishes and starts again.
    fetching: Option<Instant>,
    /// Stays as it is: no hover, no auto-close (the tour).
    held: bool,
    dirty: bool,
}

fn vu(id: &str, name: &str, volume: f32, me: bool, sm: bool) -> VoiceUser {
    VoiceUser { id: id.into(), name: name.into(), volume, self_mute: sm, is_me: me, ..Default::default() }
}

fn playlist(name: &str, image: &str) -> Playlist {
    Playlist { id: name.into(), name: name.into(), image: image.into() }
}

fn sample_toasts() -> History {
    let mut h = History::default();
    h.add(Toast { id: 1, app: "Messages".into(), title: "Dinner at 7?".into(), ..Default::default() });
    h
}

fn sample_quick() -> Quick {
    let dev = |name: &str, current| SoundDevice { id: String::new(), name: name.into(), current };
    Quick {
        wifi: Some(true),
        bluetooth: Some(true),
        mic_muted: Some(false),
        dark: true,
        outputs: vec![dev("Speakers", false), dev("WH-1000XM5", true), dev("Monitor (HDMI)", false)],
        mics: vec![dev("Microphone (USB)", true), dev("Webcam", false)],
        ..Default::default()
    }
}

impl Island {
    pub fn new() -> Self {
        let mut cfg = AppConfig::default();
        cfg.hover_expand_delay_ms = 160;
        cfg.speaker_mode = 0;
        let mut tasks = TaskManager::load();
        for t in ["Water the plants", "Call the dentist", "Send the design review notes in 2h"] {
            tasks.add_quick(t);
        }
        if let Some(id) = tasks.items.iter().find(|t| t.title.starts_with("Water")).map(|t| t.id) {
            tasks.toggle_done(id);
        }
        let mut water = WaterTracker::load();
        water.state.goal_ml = 2000;
        water.state.taken_ml = 1250;
        let sm = IslandStateMachine::new(&cfg);
        let now = Instant::now();
        let mut s = Self {
            d2d: D2dRenderer::new(),
            sm,
            hits: Default::default(),
            started: now,
            song: 0,
            media: Default::default(),
            lyrics: Default::default(),
            show_lyrics: true,
            show_lists: false,
            art: None,
            prev_art: None,
            prev_title: String::new(),
            prev_artist: String::new(),
            swap_t0: None,
            accent_from: (77.0, 171.0, 255.0),
            accent_to: (77.0, 171.0, 255.0),
            accent_t0: now,
            glide: None,
            ticker_idx: (None, None),
            swap_live: None,
            live: LiveInfo { monitors: 1, quick: sample_quick(), toasts: sample_toasts(), ..Default::default() },
            timer: TimerState::default(),
            quick: TimerState::new_quick(),
            stopwatch: Default::default(),
            focus_mode: FocusMode::Pomodoro,
            tasks,
            task_filter: TaskFilter::Today,
            task_pop: None,
            water,
            sessions: [("Spotify", 0.8, false), ("Discord", 0.55, false), ("Chrome", 0.3, true)]
                .iter()
                .enumerate()
                .map(|(i, (n, v, m))| AppAudioSession { pid: i as u32 + 1, name: n.to_string(), volume: *v, muted: *m })
                .collect(),
            discord: DiscordVoiceState {
                discord_running: true,
                in_call: true,
                rpc: RpcStatus::Ready,
                channel: Some("General".into()),
                users: vec![vu("1", "Alex", 100.0, true, false), vu("2", "Sam", 100.0, false, false), vu("3", "Jordan", 150.0, false, true), vu("4", "Riley", 60.0, false, false)],
                input_vol: 80.0,
                output_vol: 100.0,
                ..Default::default()
            },
            spotify: SpotifyState {
                status: SpStatus::Connected,
                volume: Some(0.72),
                device: "This PC".into(),
                shuffle: true,
                repeat: 1,
                track_id: "0".into(),
                context_playlist: "Late Night Drive".into(),
                liked: Some(true),
                playlists: vec![playlist("Road Trip", "road"), playlist("Focus Flow", "flow"), playlist("Late Night Drive", "drive"), playlist("Gym", "gym")],
                pins: vec![playlist("Late Night Drive", "drive")],
                playlists_loaded: true,
                queue_loaded: true,
                recent_loaded: true,
                devices: [("This PC", "Computer", true), ("Living room", "Speaker", false), ("Phone", "Smartphone", false)]
                    .iter()
                    .map(|(n, k, a)| Device { id: n.to_string(), name: n.to_string(), kind: k.to_string(), active: *a })
                    .collect(),
                devices_loaded: true,
                ..Default::default()
            },
            update: Default::default(),
            shortcuts: [("Terminal", "wt.exe"), ("Notepad", "notepad.exe")]
                .iter()
                .enumerate()
                .map(|(i, (n, t))| AppShortcut { id: i as u64 + 1, name: n.to_string(), target: t.to_string() })
                .collect(),
            shelf: [("Quarterly report.pdf", "2.4 MB"), ("harbour-at-dusk.png", "812 KB"), ("Boarding pass.pdf", "96 KB")]
                .iter()
                .map(|(n, s)| ShelfItem { path: n.to_string(), name: n.to_string(), size_label: s.to_string() })
                .collect(),
            clips: ["https://github.com/Upr1s1ng/inkpill", "Table for four, 7 pm", "#7A2B20"].iter().map(|t| ClipEntry::text(t)).collect(),
            text: Default::default(),
            focused: None,
            master_vol: 0.62,
            master_muted: false,
            brightness: BrightnessState { level: 0.7, supported: true },
            src_vol: (0.72, false),
            seek_preview: None,
            drag: None,
            press: None,
            rested: now,
            scroll: 0,
            scroll2: 0,
            sys: SysStats { cpu: 0.12, gpu: 0.08, ram: 0.58, disk: 0.64, net_down: 240_000.0, net_up: 18_000.0 },
            bt_devices: vec![crate::modules::bluetooth::BtDevice { name: "WH-1000XM5".into(), level: Some(80) }],
            sys_hist: (0..60).map(|i| Self::load_at(i as f32 - 60.0)).collect(),
            sampled: now,
            fetching: None,
            held: false,
            dirty: true,
            cfg,
        };
        s.clips[0].pinned = true;
        s
    }

    // ---- made-up PC ------------------------------------------------------

    fn load_at(t: f32) -> (f32, f32) {
        let w = |f: f32, p: f32| (t * f + p).sin() * 0.5 + 0.5;
        (0.07 + 0.22 * w(0.41, 0.0) * w(0.13, 1.0) + 0.06 * w(1.7, 2.0), 0.57 + 0.015 * w(0.05, 0.0))
    }

    /// Picks scene `n` (see `canvas.ts`).
    pub fn scene(&mut self, n: u32) {
        match n {
            // Music with lyrics.
            0 => self.play(0, 7.4),
            1 => {
                self.quick.start_quick(600, "Tea");
                self.quick.remaining_secs = 252.0;
            }
            2 => {
                let mut a = Activity::new(ActivityKind::Call, "Zoom".into());
                // The page's clock may be younger than the call.
                a.since = a.since.checked_sub(Duration::from_secs(754)).unwrap_or(a.since);
                self.live.call = Some(a);
            }
            3 => self.fetching = Instant::now().checked_sub(Duration::from_secs(9)).or(Some(Instant::now())),
            // At rest, with something to tell in every slot (`slot`).
            5 => {
                self.cfg.weather_city = "Colombo".into();
                self.live.weather = Some(Report { name: "Colombo".into(), temp: 29.0, code: 2, wind: 11.0, hours: Vec::new() });
                self.live.next_event = Some(("Design review".into(), "in 25 min".into()));
            }
            // Nothing going on.
            _ => {}
        }
        self.update_live_width();
        self.settle();
    }

    fn settle(&mut self) {
        let sm = &mut self.sm;
        for s in [&mut sm.width, &mut sm.height, &mut sm.top_offset, &mut sm.corner_radius, &mut sm.tab_fade, &mut sm.tab_pos] {
            s.value = s.target;
            s.velocity = 0.0;
        }
        self.glide = None;
        sm.width_glide = false;
        self.dirty = true;
    }

    fn play(&mut self, song: usize, at: f64) {
        let s = &SONGS[song % SONGS.len()];
        if self.media.has_track() {
            self.prev_title = std::mem::take(&mut self.media.title);
            self.prev_artist = std::mem::take(&mut self.media.artist);
            self.prev_art = self.art.take();
            self.swap_t0 = Some(Instant::now());
        }
        self.song = song % SONGS.len();
        let art = covers::cover(s.cover).map(|c| Arc::new(ArtImage { w: c.w, h: c.h, bgra: c.bgra.clone(), accent: accent_color(&c.bgra), id: song as u64 }));
        self.art = art.as_ref().and_then(|a| self.d2d.create_bitmap(a.w, a.h, &a.bgra));
        if let Some(a) = &art {
            self.accent_from = self.accent();
            self.accent_to = (a.accent.0 as f32, a.accent.1 as f32, a.accent.2 as f32);
            self.accent_t0 = Instant::now();
        }
        self.media = MediaSnapshot {
            has_session: true,
            source_app_id: "Spotify.exe".into(),
            source_name: "Spotify".into(),
            session_count: 1,
            title: s.title.into(),
            artist: s.artist.into(),
            album: s.album.into(),
            is_playing: true,
            shuffle: None,
            repeat: None,
            position_secs: at,
            duration_secs: s.secs,
            captured_at: Instant::now(),
            art,
        };
        // The eight lines come round again after a short break without words.
        let round = s.pace * 9.5;
        let mut synced = Vec::new();
        let mut t = 9.0;
        while t + round < s.secs {
            for (i, l) in s.lines.iter().enumerate() {
                synced.push(LrcLine { time_secs: t + s.pace * i as f64, text: l.to_string(), ..Default::default() });
            }
            synced.push(LrcLine { time_secs: t + s.pace * 8.0, ..Default::default() });
            t += round;
        }
        self.lyrics = LyricsResult { track_key: self.media.track_key(), synced, ..Default::default() };
        self.ticker_idx = (None, None);
        let item = |i: usize| {
            let s = &SONGS[i % SONGS.len()];
            QueueItem { title: s.title.into(), artist: s.artist.into(), ..Default::default() }
        };
        self.spotify.queue = (1..=2).map(|i| item(self.song + i)).collect();
        self.spotify.recent = (1..=2).map(|i| item(self.song + 3 - i)).collect();
        self.spotify.liked = Some(self.song == 0);
        self.spotify.track_id = self.song.to_string();
    }

    fn sample(&mut self) {
        if self.sampled.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.sampled = Instant::now();
        let t = self.started.elapsed().as_secs_f32();
        let (cpu, ram) = Self::load_at(t);
        self.sys = SysStats { cpu, ram, gpu: 0.05 + cpu * 0.6, net_down: 90_000.0 + 2_000_000.0 * cpu * cpu, net_up: 9_000.0 + 60_000.0 * cpu, ..self.sys };
        self.sys_hist.pop_front();
        self.sys_hist.push_back((cpu, ram));
        for (i, u) in self.discord.users.iter_mut().enumerate().filter(|(_, u)| !u.is_me && !u.self_mute) {
            u.speaking = ((t * 0.35 + i as f32 * 2.1).sin()) > 0.1;
        }
        self.dirty = true;
    }

    fn run_download(&mut self) {
        const SECS: f32 = 26.0;
        const MB: f32 = 1240.0;
        let Some(t0) = self.fetching else { return };
        let t = t0.elapsed().as_secs_f32();
        if t > SECS {
            self.live.download = None;
            if self.sm.state != IslandState::Peek {
                if t < SECS + 0.5 {
                    let cfg = self.cfg.clone();
                    self.sm.show_peek(PeekKind::Download, "Download complete", "holiday-video.mp4", &cfg);
                } else {
                    self.fetching = Some(Instant::now());
                }
            }
            return;
        }
        let a = self.live.download.get_or_insert_with(|| Activity::new(ActivityKind::Download, "holiday-video.mp4".into()));
        let done = MB * t / SECS;
        // Twice a second, as the app polls.
        let done = (done / 24.0).floor() * 24.0;
        let rate = 47.0 + 4.0 * (t * 0.8).floor().sin();
        a.detail = if done < 1000.0 { format!("{done:.0} MB · {rate:.1} MB/s") } else { format!("{:.2} GB · {rate:.1} MB/s", done / 1000.0) };
        a.updated = Instant::now();
    }

    // ---- as in src/os/window.rs ------------------------------------------

    fn accent(&self) -> (f32, f32, f32) {
        let t = (self.accent_t0.elapsed().as_secs_f32() / ACCENT_SECS).min(1.0);
        let t = t * t * (3.0 - 2.0 * t);
        let (a, b) = (self.accent_from, self.accent_to);
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)
    }

    fn swap(&self) -> f32 {
        self.swap_t0.map_or(1.0, |t| (t.elapsed().as_secs_f32() / SWAP_SECS).min(1.0))
    }

    fn drawer_open(&self) -> bool {
        self.show_lyrics || self.show_lists
    }

    fn lyric_key(&self) -> (Option<usize>, Option<usize>) {
        let (l, pos) = (&self.lyrics.synced, self.media.live_position_secs());
        (active_line_index(l, pos), active_line_index(l, pos + LOOKAHEAD))
    }

    fn stage(&self) -> Stage {
        activity::stage(&Running::now(&self.live, &self.media, &self.timer, &self.quick, &self.stopwatch), self.swap_live)
    }

    fn update_live_width(&mut self) {
        if self.cfg.style == IslandStyle::Minimal {
            let cfg = self.cfg.clone();
            return self.sm.set_live_width(None, &cfg);
        }
        let old_idx = self.ticker_idx;
        let mut tall = false;
        let stage = self.stage();
        self.sm.set_bubble(stage.side.is_some());
        let w = if matches!(stage.main, Some(Live::Timer | Live::Stopwatch)) {
            Some(250.0)
        } else if let (Some(Live::Agent), Some(s)) = (stage.main, &self.live.agents.summary) {
            Some(shell::agent_live_width(&self.d2d, s))
        } else if let Some(a) = stage.main.and_then(|l| self.live.activity(l)) {
            let tw = self.d2d.measure_text(&a.label, &self.d2d.font_small);
            let dw = if a.detail.is_empty() { 44.0 } else { self.d2d.measure_text(&a.detail, &self.d2d.font_semibold) };
            Some((((tw + dw + 82.0) / 12.0).ceil() * 12.0).clamp(220.0, 400.0))
        } else if stage.main == Some(Live::Music) {
            let text = if lyric_ticker_active(&self.lyrics, self.show_lyrics, true) {
                self.ticker_idx = self.lyric_key();
                let text_of = |i: Option<usize>| match i.map(|i| self.lyrics.synced[i].text.trim()) {
                    Some(t) if !t.is_empty() => t.to_string(),
                    _ => self.media.title.clone(),
                };
                let (a, b) = (text_of(self.ticker_idx.0), text_of(self.ticker_idx.1));
                let m = |t: &str| self.d2d.measure_text(t, self.d2d.lyric_font());
                if m(&b) > m(&a) { b } else { a }
            } else {
                self.ticker_idx = (None, None);
                self.media.title.clone()
            };
            let max_w = self.cfg.expanded_width + 24.0 - if stage.side.is_some() { 2.0 * shell::BUBBLE } else { 0.0 };
            crate::state::MAX_ISLAND_W.store(max_w.to_bits(), Relaxed);
            let (l1, l2) = shell::wrap_lyric(&self.d2d, &text, self.d2d.lyric_font(), max_w - 102.0);
            tall = l2.is_some();
            let m = |t: &str| self.d2d.measure_text(t, self.d2d.lyric_font());
            Some((m(&l1).max(l2.map_or(0.0, |s| m(&s))) + 102.0).clamp(252.0, max_w))
        } else {
            Some(self.hits.rest_w).filter(|w| *w > self.cfg.collapsed_width)
        };
        let to = w.map_or(self.cfg.collapsed_width, |v| v.max(self.cfg.collapsed_width));
        let line_changed = self.ticker_idx != old_idx && self.ticker_idx.1.is_some();
        let from = self.sm.width.value;
        let cfg = self.cfg.clone();
        self.sm.set_live_width(w, &cfg);
        self.sm.set_live_tall(tall, &cfg);
        if self.sm.state == IslandState::Collapsed && (to - from).abs() > 1.5 && (to - self.sm.live_width.unwrap_or(0.0)).abs() < 0.5 {
            let lines = &self.lyrics.synced;
            let kind = if line_changed {
                match self.ticker_idx {
                    (n, Some(a)) if n != Some(a) => Some(GlideKind::Line { time: lines[a].time_secs - LOOKAHEAD }),
                    (Some(n), _) => Some(GlideKind::Line { time: lines[n].time_secs }),
                    _ => None,
                }
            } else if self.swap() < 1.0 {
                self.swap_t0.map(|t0| GlideKind::Timed { t0, dur: SWAP_SECS })
            } else {
                None
            };
            if let Some(kind) = kind {
                self.glide = Some(Glide { from, to, kind });
                self.sm.width_glide = true;
            }
        }
    }

    fn apply_glide(&mut self) {
        let Some(g) = &self.glide else { return };
        let (p, ends) = match g.kind {
            GlideKind::Line { time } => (((self.media.live_position_secs() + crate::modules::lyrics::lyric_lead() - time) / 0.38) as f32, !self.media.is_playing),
            GlideKind::Timed { t0, dur } => (t0.elapsed().as_secs_f32() / dur, false),
        };
        let p = p.clamp(0.0, 1.0);
        let still = crate::state::REDUCED_MOTION.load(Relaxed);
        let e = if ends || still || self.sm.state != IslandState::Collapsed { 1.0 } else { 1.0 - (1.0 - p).powi(3) };
        if e >= 1.0 {
            if self.sm.state == IslandState::Collapsed {
                self.sm.width.value = self.sm.width.target;
            }
            self.glide = None;
            self.sm.width_glide = false;
        } else {
            self.sm.width.value = g.from + (g.to - g.from) * e;
        }
        self.sm.width.velocity = 0.0;
        self.dirty = true;
    }

    fn slider_value(&self, kind: u8, id: u32) -> f32 {
        match kind {
            shell::SLIDER_SEEK if self.media.duration_secs > 0.0 => (self.media.live_position_secs() / self.media.duration_secs) as f32,
            shell::SLIDER_VOLUME => self.master_vol,
            shell::SLIDER_BRIGHTNESS => self.brightness.level,
            shell::SLIDER_SRC => self.src_vol.0,
            shell::SLIDER_DC_IN => self.discord.input_vol / 100.0,
            shell::SLIDER_DC_OUT => self.discord.output_vol / 200.0,
            shell::SLIDER_DC_USER => self.discord.users.get(id as usize).map_or(0.5, |u| u.volume / 200.0),
            _ => self.sessions.iter().find(|s| s.pid == id).map_or(0.5, |s| s.volume),
        }
    }

    fn apply_slider(&mut self, kind: u8, id: u32, ratio: f32, commit: bool) {
        let ratio = ratio.clamp(0.0, 1.0);
        match kind {
            shell::SLIDER_SEEK if !commit => self.seek_preview = Some(ratio),
            shell::SLIDER_SEEK => {
                self.seek_preview = None;
                self.seek(self.media.duration_secs * ratio as f64);
            }
            shell::SLIDER_VOLUME => (self.master_vol, self.master_muted) = (ratio, self.master_muted && ratio == 0.0),
            shell::SLIDER_BRIGHTNESS => self.brightness.level = ratio,
            shell::SLIDER_SRC => {
                self.src_vol = (ratio, false);
                self.spotify.volume = Some(ratio);
            }
            shell::SLIDER_DC_IN => self.discord.input_vol = ratio * 100.0,
            shell::SLIDER_DC_OUT => self.discord.output_vol = ratio * 200.0,
            shell::SLIDER_DC_USER => {
                if let Some(u) = self.discord.users.get_mut(id as usize) {
                    u.volume = ratio * 200.0;
                }
            }
            _ => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.pid == id) {
                    s.volume = ratio;
                }
            }
        }
        self.dirty = true;
    }

    fn seek(&mut self, to: f64) {
        self.media.position_secs = to.clamp(0.0, (self.media.duration_secs - 1.0).max(0.0));
        self.media.captured_at = Instant::now();
    }

    fn focus(&mut self, input: Option<u8>) {
        self.focused = input;
        if input != Some(NAV) {
            self.hits.nav = None;
        }
        self.sm.input_focused = input.is_some();
        self.dirty = true;
    }

    fn select_tab(&mut self, tab: ExpandedTab) {
        if self.sm.active_tab != tab {
            (self.scroll, self.scroll2) = (0, 0);
        }
        self.sm.expanded_h = self.want_height(tab);
        self.hits.nav = None;
        let cfg = self.cfg.clone();
        self.sm.expand(tab, &cfg);
    }

    fn want_height(&self, tab: ExpandedTab) -> f32 {
        let lists = shell::Lists {
            live: &self.live,
            tasks: self.tasks.filtered(self.task_filter).len(),
            files: self.shelf.len(),
            clips: self.clips.len(),
            apps: self.sessions.len(),
            bluetooth: self.bt_devices.len(),
        };
        shell::list_height(&self.cfg, tab, &lists)
            .unwrap_or_else(|| expanded_height_for(&self.cfg, tab, self.media.has_session, self.drawer_open(), self.show_lists))
    }

    fn close(&mut self) {
        if !self.held {
            let cfg = self.cfg.clone();
            self.sm.pinned_open = false;
            self.sm.collapse(&cfg);
        }
    }

    fn say(&mut self, kind: PeekKind, title: &str, sub: &str) {
        let cfg = self.cfg.clone();
        self.sm.show_peek(kind, title, sub, &cfg);
        self.dirty = true;
    }

    /// Something a web page can't do.
    fn only_in_app(&mut self, title: &str) {
        self.close();
        self.say(PeekKind::Info, title, "That part only works in the app");
    }

    fn run_command(&mut self, cmd: Command) {
        let (kind, title, sub): (PeekKind, &str, String) = match cmd.kind {
            CmdKind::Calc | CmdKind::Convert => {
                let Some(text) = cmd.copy else { return };
                (PeekKind::Copied, "Copied", text)
            }
            CmdKind::Timer { secs, label } => {
                self.quick.start_quick(secs, &label);
                self.focus_mode = FocusMode::Timer;
                let words = command::fmt_words(secs);
                (PeekKind::Timer, "Timer started", if label.is_empty() { words } else { format!("{words} · {label}") })
            }
            CmdKind::Stopwatch => {
                self.stopwatch.start();
                self.focus_mode = FocusMode::Stopwatch;
                (PeekKind::Timer, "Stopwatch running", "Open the Focus tab to lap".into())
            }
            CmdKind::Accent(c) => {
                self.accent_from = self.accent();
                self.accent_to = ((c >> 16) as f32, ((c >> 8) & 255) as f32, (c & 255) as f32);
                self.accent_t0 = Instant::now();
                (PeekKind::Info, "Accent colour set", format!("#{c:06X}"))
            }
            _ => (PeekKind::Info, "Not on this page", "That part only works in the app".into()),
        };
        self.text[0].clear();
        self.focus(None);
        self.close();
        self.say(kind, title, &sub);
    }

    fn act(&mut self, act: UiAction) {
        use UiAction::*;
        let cfg = self.cfg.clone();
        match act {
            ToggleExpand => {
                if self.sm.state == IslandState::Expanded {
                    self.close();
                } else {
                    self.sm.toggle_expand(&cfg);
                }
            }
            Collapse => {
                self.focus(None);
                self.close();
            }
            SwapActivity => {
                let s = self.stage();
                self.swap_live = if self.swap_live.is_some_and(|(over, _)| s.side == Some(over)) { None } else { s.main.zip(s.side) };
                self.update_live_width();
            }
            TogglePin => self.sm.pinned_open = !self.sm.pinned_open,
            SelectTab(ExpandedTab::Alerts) => self.only_in_app("Lists your notifications"),
            SelectTab(ExpandedTab::Settings) => self.only_in_app("Settings has its own window"),
            SelectTab(t) => {
                self.focus(None);
                self.select_tab(t);
            }
            FocusInput(n) => self.focus(Some(n)),
            FillSearch(i) => {
                self.text[0] = command::HINTS[i as usize].fill.into();
                self.focus(Some(0));
                self.search();
            }
            Found(i) => match self.live.finder.hits.get(i as usize).map(|h| h.act.clone()) {
                Some(Do::Fill(n)) => return self.act(FillSearch(n)),
                Some(a) => {
                    self.text[0].clear();
                    self.focus(None);
                    self.only_in_app(match a {
                        Do::Launch(_) => "Opens the app",
                        Do::Clip(_) => "Pastes it where you were",
                        Do::Web => "Searches the web",
                        _ => "Opens the file",
                    });
                }
                None => {}
            },
            FoundFolder(_) => self.only_in_app("Shows it in its folder"),
            SubmitSearch => match command::parse(&self.text[0], &self.shortcuts) {
                Some(c) => self.run_command(c),
                None if !self.text[0].trim().is_empty() => {
                    self.text[0].clear();
                    self.focus(None);
                    self.only_in_app("Searches the web");
                }
                None => {}
            },
            MediaTogglePlay => {
                self.media.position_secs = self.media.live_position_secs();
                self.media.captured_at = Instant::now();
                self.media.is_playing = !self.media.is_playing;
            }
            MediaNext => self.play(self.song + 1, 0.0),
            MediaPrev => self.play(self.song + SONGS.len() - 1, 0.0),
            MediaSkip(s) => self.seek(self.media.live_position_secs() + s as f64),
            SeekLyric(ms) => self.seek(ms as f64 / 1000.0),
            MediaToggleLyrics => {
                self.show_lyrics = self.show_lists || !self.show_lyrics;
                self.show_lists = false;
            }
            ToggleSourceMute => self.src_vol.1 = !self.src_vol.1,
            ToggleMasterMute => self.master_muted = !self.master_muted,
            ToggleAppMute(pid) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.pid == pid) {
                    s.muted = !s.muted;
                }
            }
            SpShuffle => self.spotify.shuffle = !self.spotify.shuffle,
            SpRepeat => self.spotify.repeat = (self.spotify.repeat + 1) % 3,
            SpLike => self.spotify.liked = Some(!self.spotify.liked.unwrap_or(false)),
            SpLists => {
                self.show_lists = !self.show_lists;
                self.scroll = 0;
            }
            SpView(v) => {
                self.scroll = 0;
                self.spotify.view = v;
            }
            SpPlay(i) => {
                if let Some((p, _)) = playlist_rows(&self.spotify).get(i) {
                    self.spotify.context_playlist = p.id.clone();
                    self.play(self.song + 1, 0.0);
                }
            }
            SpPin(i) => {
                if let Some((p, pinned)) = playlist_rows(&self.spotify).get(i).cloned() {
                    if pinned {
                        self.spotify.pins.retain(|x| x.id != p.id);
                    } else {
                        self.spotify.pins.push(p);
                    }
                }
            }
            SpTrack(i) => self.play(self.song + 2 - i.min(1), 0.0),
            SpDevice(i) => self.spotify.devices.iter_mut().enumerate().for_each(|(k, d)| d.active = k == i),
            DiscordMute => self.discord.muted = !self.discord.muted,
            DiscordDeafen => {
                self.discord.deafened = !self.discord.deafened;
                self.discord.muted = self.discord.deafened;
            }
            DiscordMuteUser(i) => {
                if let Some(u) = self.discord.users.get_mut(i as usize) {
                    u.muted = !u.muted;
                }
            }
            SetTaskFilter(f) => (self.task_filter, self.scroll) = (f, 0),
            AddTask => {
                let raw = std::mem::take(&mut self.text[1]);
                self.tasks.add_quick(&raw);
            }
            ToggleTask(id) => {
                let done = |s: &Self| s.tasks.items.iter().find(|t| t.id == id).map(|t| t.done);
                let was = done(self);
                self.tasks.toggle_done(id);
                if was == Some(false) && done(self) == Some(true) {
                    self.task_pop = Some((id, Instant::now()));
                }
            }
            DeleteTask(id) => self.tasks.delete(id),
            ClearCompletedTasks => self.tasks.clear_completed(),
            SetFocusMode(m) => self.focus_mode = m,
            TimerToggle => self.countdown().toggle(),
            TimerReset => self.countdown().reset(),
            TimerAdjust(m) => self.countdown().adjust_minutes(m as i64),
            TimerPreset(s, brk) => self.timer.set_preset(s, if brk { "Break" } else { "Focus" }),
            QuickTimer(s) => {
                self.quick.start_quick(s, "Timer");
                self.focus_mode = FocusMode::Timer;
            }
            StopwatchToggle => self.stopwatch.toggle(),
            StopwatchLap => self.stopwatch.lap(),
            StopwatchReset => self.stopwatch.reset(),
            WaterAdd(ml) => self.water.add_drink(ml),
            WaterUndo => self.water.remove_drink(250),
            WaterResetDay => self.water.reset_day(),
            RemoveShelfItem(i) if i < self.shelf.len() => drop(self.shelf.remove(i)),
            ClearShelf => self.shelf.clear(),
            RemoveClip(i) if i < self.clips.len() => drop(self.clips.remove(i)),
            PinClip(i) if i < self.clips.len() => self.clips[i].pinned = !self.clips[i].pinned,
            ClearClips => self.clips.retain(|c| c.pinned),
            LaunchShortcut(_) => self.only_in_app("Opens the app"),
            OpenShelfItem(_) | RevealShelfItem(_) => self.only_in_app("Opens the file"),
            CopyClip(_) => self.only_in_app("Pastes it where you were"),
            ShelfMenu(i) => self.live.shelf_menu = self.shelf.get(i).map(|s| s.path.clone()),
            ShelfBack => self.live.shelf_menu = None,
            ShelfDo(_) | ShelfZipAll => self.only_in_app("Works on your files"),
            LyricSync(_) | MediaCycleSource => {}
            ToggleRadio(wifi) => {
                let q = &mut self.live.quick;
                let on = if wifi { &mut q.wifi } else { &mut q.bluetooth };
                *on = on.map(|o| !o);
            }
            MicMute => self.live.quick.mic_muted = self.live.quick.mic_muted.map(|m| !m),
            DarkMode => self.live.quick.dark = !self.live.quick.dark,
            QuickView(v) => self.live.quick.view = v,
            UseOutput(i) => (0..).zip(&mut self.live.quick.outputs).for_each(|(n, d)| d.current = n == i),
            UseMic(i) => (0..).zip(&mut self.live.quick.mics).for_each(|(n, d)| d.current = n == i),
            KeepAwake(mins) => {
                self.live.quick.awake = Some(Awake::starting(crate::util::unix_now(), mins));
                self.live.quick.view = SoundView::Apps;
            }
            AwakeOff => self.live.quick.awake = None,
            CopyCode(_) => {
                let cfg = self.cfg.clone();
                self.sm.collapse(&cfg);
                self.say(PeekKind::Copied, "Copied", CODE);
            }
            AgentAnswer(..) => {
                if self.live.agents.ask.as_ref().is_some_and(|a| a.shown.elapsed() < ASK_GUARD) {
                    return;
                }
                self.end_ask();
            }
            // There is no window to bring forward here.
            AgentOpen => {}
            _ => self.only_in_app("Not on this page"),
        }
        self.update_live_width();
        self.dirty = true;
    }

    fn countdown(&mut self) -> &mut TimerState {
        if self.focus_mode == FocusMode::Timer { &mut self.quick } else { &mut self.timer }
    }

    /// Alert `n`, as if it had just happened (see `canvas.ts`).
    pub fn alert(&mut self, n: u32) {
        self.focus(None);
        self.close();
        let (k, t, s) = match n {
            0 => (PeekKind::Volume { level: self.master_vol, muted: false }, "Volume", ""),
            1 => (PeekKind::Bluetooth { connected: true, level: Some(80) }, "Bluetooth connected", "WH-1000XM5"),
            2 => (PeekKind::Charging { pct: 78, plugged: true }, "Charging", "Power adapter connected"),
            3 => (PeekKind::Download, "Download complete", "holiday-video.mp4"),
            4 => (PeekKind::CapsLock(true), "Caps Lock", ""),
            5 => (PeekKind::Toast(1), "Dinner at 7?", "Messages · Alex: I booked the\nusual table"),
            6 => (PeekKind::Network { kind: NetKind::Offline, up: false }, "No internet", "Connection lost"),
            _ => (PeekKind::Water, "Time to drink", "1250 of 2000 ml today"),
        };
        // A new one replaces the last at once: here somebody pressed a button for it.
        let cfg = self.cfg.clone();
        self.sm.collapse(&cfg);
        self.say(k, t, s);
    }

    /// One moment of the day on the home page (see `day.ts`). Each starts from nothing, so they
    /// can come in any order.
    pub fn moment(&mut self, n: u32) {
        self.focus(None);
        self.cfg.slots = [Slot::Nothing, Slot::Eyes, Slot::Nothing];
        self.cfg.mascot_idle_secs = 3;
        let cfg = self.cfg.clone();
        self.sm.pinned_open = false;
        self.sm.collapse(&cfg);
        self.live.agents = Default::default();
        self.live.download = None;
        self.fetching = None;
        self.quick = TimerState::new_quick();
        self.swap_live = None;
        self.show_lyrics = true;
        match n {
            0 => {
                self.play(2, 6.0);
                self.alert(1);
            }
            1 => self.show_ask(),
            2 => {
                self.live.toasts.add(Toast { id: 2, app: "Messages".into(), title: "Example Bank".into(), code: Some(CODE.into()), ..Default::default() });
                self.say(PeekKind::Toast(2), "Example Bank", "Your security code is 482913");
                // It waits for the reader.
                if let Some(p) = &mut self.sm.peek {
                    p.duration_secs = 120.0;
                }
            }
            3 => {
                self.play(1, 7.0);
                self.quick.start_quick(240, "Tea");
                self.focus_mode = FocusMode::Timer;
            }
            4 | 5 => {
                self.media = Default::default();
                self.art = None;
                self.lyrics = Default::default();
                if n == 4 {
                    self.fetching = Instant::now().checked_sub(Duration::from_secs(9)).or(Some(Instant::now()));
                }
            }
            _ => {}
        }
        self.run_download();
        self.update_live_width();
        self.dirty = true;
    }

    /// What the closed island shows at `place` (0 left, 1 centre, 2 right).
    pub fn slot(&mut self, place: usize, k: usize) {
        self.cfg.slots[place.min(2)] = Slot::ALL[k % Slot::ALL.len()].0;
        self.show_rest();
    }

    /// 0 on the top edge, 1 a floating pill, 2 a thin bar.
    pub fn style(&mut self, k: u32) {
        self.cfg.style = match k {
            1 => IslandStyle::FloatingPill,
            2 => IslandStyle::Minimal,
            _ => IslandStyle::TopEdge,
        };
        self.show_rest();
        let cfg = self.cfg.clone();
        self.sm.apply_targets(&cfg);
    }

    /// Back to the closed island, so that a change to it can be seen.
    fn show_rest(&mut self) {
        self.focus(None);
        self.sm.pinned_open = false;
        let cfg = self.cfg.clone();
        self.sm.collapse(&cfg);
        self.dirty = true;
    }

    fn show_ask(&mut self) {
        let rows = shell::ask_rows(&self.d2d, "npm install --save-dev vite\nfolder: C:\\Projects\\weather-station");
        let size = shell::ask_size(rows.len());
        let (now, hold) = (Instant::now(), Duration::from_secs(60));
        self.live.agents.ask = Some(Ask {
            id: 1,
            agent: Agent::Claude,
            project: "weather-station".into(),
            tool: "Bash".into(),
            rows,
            top: 0,
            shown: now,
            until: now + hold,
            hold,
            more: 0,
        });
        let cfg = self.cfg.clone();
        self.sm.show_ask(1, String::new(), String::new(), size, &cfg);
    }

    /// Answered or out of time: Claude gets on with it.
    fn end_ask(&mut self) {
        self.live.agents.ask = None;
        self.live.agents.summary = Some(Summary { show: Show::Working, count: 1, loud: true, label: "weather-station".into(), detail: "working" });
        let cfg = self.cfg.clone();
        self.sm.collapse(&cfg);
    }

    /// Shows a tab and keeps the panel open.
    pub fn hold_tab(&mut self, i: usize) {
        self.held = true;
        self.sm.pinned_open = true;
        self.focus(None);
        self.select_tab(ExpandedTab::ALL[i.min(7)]);
        self.dirty = true;
    }

    pub fn type_text(&mut self, s: &str) {
        if let Some(t) = self.focused.and_then(|n| self.text.get_mut(n as usize)) {
            *t = s.chars().take(80).collect();
        }
        if self.focused == Some(0) {
            self.search();
        }
        self.dirty = true;
    }

    /// The list under the search box, out of a few invented things.
    fn search(&mut self) {
        let apps = ["Calculator", "Calendar", "Notepad", "Paint", "Photos", "Terminal"].map(|n| App { name: n.into(), id: String::new() });
        let file = |p: &str, folder| FileHit { path: p.into(), folder };
        let files = vec![
            file("C:\\Users\\Alex\\Documents\\Quarterly report.pdf", false),
            file("C:\\Users\\Alex\\Pictures\\harbour-at-dusk.png", false),
            file("C:\\Users\\Alex\\Documents\\Notes from Friday.docx", false),
            file("C:\\Users\\Alex\\Photos 2026", true),
        ];
        let q = self.text[0].to_lowercase();
        let files = files.into_iter().filter(|f| q.len() > 1 && f.path.rsplit('\\').next().is_some_and(|n| n.to_lowercase().contains(q.trim()))).collect();
        let src = Sources { apps: &apps, clips: self.clips.iter().map(|c| c.text.as_str()).collect(), ..Default::default() };
        self.live.finder.search(&self.text[0], &src);
        self.live.finder.files(&self.text[0], files, &src);
    }

    /// Opens Home with `s` in the search box.
    pub fn ask(&mut self, s: &str) {
        self.select_tab(ExpandedTab::Today);
        self.focus(Some(0));
        self.type_text(s);
    }

    /// 0 next, 1 previous, 2 right, 3 left, 4 press, 5 escape.
    pub fn key(&mut self, k: u32) {
        self.dirty = true;
        match (k, self.focused) {
            (0 | 1, Some(0)) => {
                let above = command::parse(&self.text[0], &self.shortcuts).is_some() as usize;
                let rows = self.live.finder.hits.len() + above;
                return self.live.finder.step(rows, k == 1);
            }
            (4, Some(0)) => {
                let above = command::parse(&self.text[0], &self.shortcuts).is_some() as usize;
                return match self.live.finder.sel.checked_sub(above) {
                    Some(i) if !self.text[0].trim().is_empty() => self.act(UiAction::Found(i as u8)),
                    _ => self.act(UiAction::SubmitSearch),
                };
            }
            (4, Some(1)) => return self.act(UiAction::AddTask),
            (4, Some(2)) => return self.only_in_app("Pins an app"),
            (5, Some(0..=3)) => {
                self.text.iter_mut().for_each(String::clear);
                return self.focus(None);
            }
            (5, _) => {
                self.focus(None);
                return self.close();
            }
            _ => {}
        }
        if self.sm.state != IslandState::Expanded {
            if k == 4 {
                self.act(UiAction::ToggleExpand);
                self.focus(Some(NAV));
            }
            return;
        }
        let items = self.hits.nav_items();
        let n = items.len();
        let cur = self.hits.nav.filter(|i| *i < n);
        let step = |back: bool| if n == 0 { None } else { Some(cur.map_or(if back { n - 1 } else { 0 }, |i| (i + if back { n - 1 } else { 1 }) % n)) };
        match (k, cur.map(|i| items[i].1)) {
            (2 | 3, Some(NavItem::Slider(s, id))) => {
                let v = self.slider_value(s, id) + if k == 2 { 0.05 } else { -0.05 };
                self.apply_slider(s, id, v, true);
            }
            (4, Some(NavItem::Act(a))) => self.act(a),
            (4, _) => {}
            _ => {
                let to = step(k == 1 || k == 3);
                self.focus(Some(NAV));
                self.hits.nav = to;
            }
        }
    }

    pub fn pointer(&mut self, kind: u32, x: f32, y: f32) {
        self.dirty = true;
        match kind {
            0 => self.pointer_move(x, y),
            1 => {
                self.pointer_move(x, y);
                if let Some((r, k, id)) = self.hits.slider_at(x, y) {
                    self.drag = Some((k, id));
                    self.apply_slider(k, id, (x - r.x) / r.w.max(1.0), false);
                } else if matches!(self.sm.state, IslandState::Collapsed | IslandState::Peek) {
                    self.press = Some(Press { x, y, scrub: None, done: false });
                }
            }
            2 => {
                if let Some(p) = self.press.take() {
                    if let (Some(_), Some(r)) = (p.scrub, self.seek_preview.take()) {
                        return self.apply_slider(shell::SLIDER_SEEK, 0, r, true);
                    }
                    if p.done {
                        return;
                    }
                }
                if let Some((k, id)) = self.drag.take() {
                    if let Some(r) = self.ratio(k, id, x) {
                        self.apply_slider(k, id, r, true);
                    }
                    self.seek_preview = None;
                } else if let Some(a) = self.hits.hit_test(x, y) {
                    self.act(a);
                } else if self.focused.is_some() {
                    self.focus(None);
                }
            }
            _ if self.drag.is_none() => {
                self.sm.look_x = 0.0;
                self.hits.mouse = None;
                let cfg = self.cfg.clone();
                self.sm.on_hover_change(false, &cfg);
            }
            _ => {}
        }
    }

    fn ratio(&self, kind: u8, id: u32, x: f32) -> Option<f32> {
        self.hits.sliders.iter().find(|(_, k, i)| *k == kind && *i == id).map(|(r, _, _)| ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0))
    }

    fn pointer_move(&mut self, x: f32, y: f32) {
        let cw = self.cfg.expanded_width + PAD;
        self.sm.update_cursor_look(x, cw * 0.5);
        let prev = self.hits.mouse.replace((x, y));
        if let Some(p) = &mut self.press {
            if p.done {
                return;
            }
            let (dx, dy) = (x - p.x, y - p.y);
            match self.sm.state {
                IslandState::Peek if dy < -12.0 => {
                    p.done = true;
                    let cfg = self.cfg.clone();
                    return self.sm.dismiss_peek(&cfg);
                }
                IslandState::Collapsed => {
                    self.sm.restart_hover_dwell();
                    if p.scrub.is_none() && dx.abs() > 10.0 && self.media.has_track() {
                        p.scrub = Some((self.media.live_position_secs() / self.media.duration_secs) as f32);
                    }
                    if let Some(from) = p.scrub {
                        self.seek_preview = Some((from + dx / self.sm.width.value.max(1.0)).clamp(0.0, 1.0));
                        return;
                    }
                }
                _ => {}
            }
        }
        if prev != self.hits.mouse {
            self.hits.tip_on = false;
            self.rested = Instant::now();
        }
        if prev.is_some_and(|(ox, oy)| (x - ox).abs() + (y - oy).abs() > 5.0) {
            self.sm.restart_hover_dwell();
        }
        let b = self.bounds();
        let inside = x >= b[0] && x <= b[0] + b[2] && y <= b[1] + b[3] + 1.0;
        if inside != self.sm.hover_active && self.drag.is_none() {
            let cfg = self.cfg.clone();
            self.sm.on_hover_change(inside, &cfg);
        }
        if let Some((k, id)) = self.drag {
            if let Some(r) = self.ratio(k, id, x) {
                self.apply_slider(k, id, r, false);
            }
        }
    }

    /// Returns whether the island used the scroll (else the page takes it).
    pub fn wheel(&mut self, up: bool) -> bool {
        self.dirty = true;
        if matches!(self.sm.state, IslandState::Collapsed | IslandState::Peek) {
            return false;
        }
        let over = |r: Option<shell::Rect>| r.is_some_and(|r| self.hits.hovered(r));
        let step = |v: usize, max: usize| if up { v.saturating_sub(1) } else { (v + 1).min(max) };
        if over(self.hits.scroll_area) && self.hits.scroll_max > 0 {
            self.scroll = step(self.scroll, self.hits.scroll_max);
        } else if over(self.hits.scroll_area2) && self.hits.scroll_max2 > 0 {
            self.scroll2 = step(self.scroll2, self.hits.scroll_max2);
        } else {
            return false;
        }
        true
    }

    /// Island rectangle on the canvas.
    pub fn bounds(&self) -> [f32; 4] {
        let w = self.sm.width.value;
        [(self.cfg.expanded_width + PAD - w) * 0.5, self.sm.top_offset.value, w, self.sm.height.value]
    }

    /// Moves everything on. Returns milliseconds until the next look is worth it (0 = next frame).
    pub fn tick(&mut self) -> u32 {
        self.sample();
        self.run_download();
        if let Some(a) = &self.live.agents.ask {
            self.dirty = true;
            if a.until <= Instant::now() {
                self.end_ask();
            }
        }
        if self.media.is_playing && self.media.live_position_secs() >= self.media.duration_secs - 0.05 {
            self.play(self.song + 1, 0.0);
            self.update_live_width();
        }
        if self.timer.tick() {
            self.say(PeekKind::Timer, "Focus session done", "Nice work, take a short break");
        }
        if self.quick.tick() {
            let l = self.quick.label.clone();
            self.say(PeekKind::Timer, "Time's up", &l);
        }
        if let Some(t) = self.tasks.pop_due_reminder() {
            self.say(PeekKind::Task, "Reminder", &t);
        }
        if self.show_lyrics && self.media.is_playing && self.lyric_key() != self.ticker_idx || self.live.download.is_some() {
            self.update_live_width();
        }
        let want = self.want_height(self.sm.active_tab);
        let cfg = self.cfg.clone();
        self.sm.set_expanded_height(want, &cfg);
        let playing = self.media.is_playing && self.media.has_track();
        let main = self.stage().main;
        self.sm.update_mascot_idle(&cfg, main.is_some());
        let out = self.sm.tick(&cfg);
        self.apply_glide();
        if !self.hits.tip_on && self.hits.mouse.is_some() && self.sm.state == IslandState::Expanded && self.rested.elapsed().as_millis() > 450 {
            self.hits.tip_on = true;
            self.dirty = true;
        }
        self.dirty |= out.needs_repaint;
        let pop = self.task_pop.is_some_and(|(_, t)| t.elapsed().as_secs_f32() < 0.45);
        let moving = out.needs_repaint || self.glide.is_some() || self.swap() < 1.0 || pop || self.accent_t0.elapsed().as_secs_f32() < ACCENT_SECS;
        if moving || out.needs_timer {
            return 0;
        }
        match self.sm.state {
            IslandState::Expanded => match self.sm.active_tab {
                ExpandedTab::Media | ExpandedTab::Today if playing => 16,
                ExpandedTab::Water => 16,
                ExpandedTab::Timer if self.stopwatch.running => 33,
                _ => 250,
            },
            _ if main == Some(Live::Music) && lyric_ticker_active(&self.lyrics, self.show_lyrics, true) => {
                // Smooth while one line makes way for the next; in between only the light moves on.
                let pos = self.media.live_position_secs();
                let near = self.lyrics.synced.iter().any(|l| (-0.2..1.0).contains(&(pos - l.time_secs)));
                if near { 16 } else { 33 }
            }
            _ if main.is_some() => 50,
            _ => 120,
        }
    }

    pub fn draw(&mut self) {
        self.dirty = false;
        let rest_w = self.hits.rest_w;
        let (swap, power) = (self.swap(), PowerInfo { has_battery: true, pct: 78, charging: false, ac: false });
        if swap >= 1.0 {
            self.prev_art = None;
        }
        let filtered = self.tasks.filtered(self.task_filter);
        let open = self.tasks.open_count();
        let home = self.sm.state == IslandState::Expanded && self.sm.active_tab == ExpandedTab::Today && !self.text[0].is_empty();
        let cmd = if home { command::parse(&self.text[0], &self.shortcuts) } else { None };
        let (r, g, b) = self.accent();
        let data = ShellData {
            live: &self.live,
            stage: self.stage(),
            anim_t: self.started.elapsed().as_secs_f32(),
            still: None,
            media: &self.media,
            art: self.art.as_ref(),
            shot: None,
            lyrics: &self.lyrics,
            show_lyrics: self.show_lyrics,
            show_lists: self.show_lists,
            sp_ctl: self.media.has_session,
            settings_page: 0,
            src_vol: Some(self.src_vol),
            prev_art: self.prev_art.as_ref(),
            art_swap: swap,
            prev_title: &self.prev_title,
            prev_artist: &self.prev_artist,
            swap,
            seek_preview: self.seek_preview,
            master_vol: self.master_vol,
            master_muted: self.master_muted,
            brightness: self.brightness,
            app_sessions: &self.sessions,
            discord: &self.discord,
            spotify: &self.spotify,
            update: &self.update,
            search_text: &self.text[0],
            task_input: &self.text[1],
            app_input: &self.text[2],
            clip_find: &self.text[3],
            focused_input: self.focused,
            task_filter: self.task_filter,
            tasks: &filtered,
            open_tasks: open,
            done_tasks: self.tasks.items.len() - open,
            next_task: self.tasks.next_due(),
            timer: &self.timer,
            quick: &self.quick,
            stopwatch: &self.stopwatch,
            focus_mode: self.focus_mode,
            command: cmd.as_ref(),
            accent: rgba(r as u8, g as u8, b as u8, 1.0),
            shortcuts: &self.shortcuts,
            shelf: &self.shelf,
            clips: &self.clips,
            water: &self.water.state,
            power: Some(power),
            autostart: true,
            scroll: self.scroll,
            scroll2: self.scroll2,
            drag_active: false,
            sensors: Default::default(),
            sys: self.sys,
            sys_hist: &self.sys_hist,
            top_proc: Some(("chrome.exe".into(), 0.04)),
            bt_devices: &self.bt_devices,
            task_pop: self.task_pop.map(|(id, t)| (id, t.elapsed().as_secs_f32() / 0.45)).filter(|p| p.1 < 1.0),
        };
        draw_shell(&self.d2d, &self.sm, &self.cfg, &data, self.cfg.expanded_width + PAD, &mut self.hits);
        // The slots say how much room they want while they are drawn.
        if self.hits.rest_w != rest_w {
            self.update_live_width();
            self.dirty = true;
        }
    }

    /// 1 a hand cursor, 2 a text box has the keyboard, 4 needs drawing, 8 open, 16 playing.
    pub fn flags(&self) -> u32 {
        let click = self.hits.over_interactive() || (self.sm.state != IslandState::Expanded && self.hits.mouse.is_some());
        u32::from(click)
            | u32::from(self.focused.is_some_and(|n| n < 3)) << 1
            | u32::from(self.dirty) << 2
            | u32::from(self.sm.state == IslandState::Expanded) << 3
            | u32::from(self.media.is_playing) << 4
    }

    pub fn label(&self) -> String {
        self.hits.nav_label().unwrap_or_default()
    }

    pub fn tab(&self) -> usize {
        ExpandedTab::ALL.iter().position(|t| *t == self.sm.active_tab).unwrap_or(0)
    }

    pub fn fonts_ready(&mut self) {
        self.d2d.forget_widths();
        self.update_live_width();
        self.dirty = true;
    }
}

// ---- what canvas.ts calls ---------------------------------------------------

thread_local! {
    static ISLANDS: RefCell<Vec<Island>> = const { RefCell::new(Vec::new()) };
    static BUF: RefCell<[u8; 256]> = const { RefCell::new([0; 256]) };
}

fn with<T>(i: usize, f: impl FnOnce(&mut Island) -> T) -> T {
    ISLANDS.with(|v| f(&mut v.borrow_mut()[i]))
}

fn taken(len: usize) -> String {
    BUF.with(|b| String::from_utf8_lossy(&b.borrow()[..len.min(256)]).into_owned())
}

#[no_mangle]
pub extern "C" fn create(scene: u32) -> usize {
    ISLANDS.with(|v| {
        let mut v = v.borrow_mut();
        v.push(Island::new());
        let i = v.len() - 1;
        v[i].scene(scene);
        i
    })
}

#[no_mangle]
pub extern "C" fn buffer() -> *mut u8 {
    BUF.with(|b| b.as_ptr() as *mut u8)
}

#[no_mangle]
pub extern "C" fn tick(i: usize) -> u32 {
    with(i, Island::tick)
}

#[no_mangle]
pub extern "C" fn draw(i: usize) {
    with(i, Island::draw)
}

#[no_mangle]
pub extern "C" fn flags(i: usize) -> u32 {
    with(i, |s| s.flags())
}

/// `n`: 0 x, 1 y, 2 width with the bubble, 3 height.
#[no_mangle]
pub extern "C" fn bound(i: usize, n: usize) -> f32 {
    with(i, |s| {
        let bubble = n == 2 && s.sm.state == IslandState::Collapsed && s.stage().side.is_some();
        s.bounds()[n & 3] + if bubble { shell::BUBBLE } else { 0.0 }
    })
}

/// `kind`: 0 move, 1 down, 2 up, 3 leave.
#[no_mangle]
pub extern "C" fn pointer(i: usize, kind: u32, x: f32, y: f32) {
    with(i, |s| s.pointer(kind, x, y))
}

#[no_mangle]
pub extern "C" fn wheel(i: usize, up: u32) -> u32 {
    with(i, |s| s.wheel(up != 0)) as u32
}

#[no_mangle]
pub extern "C" fn key(i: usize, k: u32) {
    with(i, |s| s.key(k))
}

#[no_mangle]
pub extern "C" fn type_text(i: usize, len: usize) {
    with(i, |s| s.type_text(&taken(len)))
}

#[no_mangle]
pub extern "C" fn ask(i: usize, len: usize) {
    with(i, |s| s.ask(&taken(len)))
}

#[no_mangle]
pub extern "C" fn alert(i: usize, n: u32) {
    with(i, |s| s.alert(n))
}

#[no_mangle]
pub extern "C" fn moment(i: usize, n: u32) {
    with(i, |s| s.moment(n))
}

#[no_mangle]
pub extern "C" fn slot(i: usize, place: usize, k: usize) {
    with(i, |s| s.slot(place, k))
}

#[no_mangle]
pub extern "C" fn style(i: usize, k: u32) {
    with(i, |s| s.style(k))
}

/// Opens it as a click would, or closes it.
#[no_mangle]
pub extern "C" fn show_home(i: usize, on: u32) {
    with(i, |s| if on != 0 { s.select_tab(ExpandedTab::Today) } else { s.close() })
}

#[no_mangle]
pub extern "C" fn hold_tab(i: usize, n: usize) {
    with(i, |s| s.hold_tab(n))
}

#[no_mangle]
pub extern "C" fn tab(i: usize) -> usize {
    with(i, |s| s.tab())
}

/// Name of the focused control, written to `buffer`; returns its length.
#[no_mangle]
pub extern "C" fn label(i: usize) -> usize {
    give(&with(i, |s| s.label()))
}

/// What the box being typed in holds, written to `buffer`; returns its length.
#[no_mangle]
pub extern "C" fn typed(i: usize) -> usize {
    give(&with(i, |s| s.focused.and_then(|n| s.text.get(n as usize)).cloned().unwrap_or_default()))
}

fn give(s: &str) -> usize {
    let n = s.len().min(256);
    BUF.with(|b| b.borrow_mut()[..n].copy_from_slice(&s.as_bytes()[..n]));
    n
}

#[no_mangle]
pub extern "C" fn fonts_ready(i: usize) {
    with(i, Island::fonts_ready)
}

/// The app's own light theme, for the whole page at once.
#[no_mangle]
pub extern "C" fn light(on: u32) {
    crate::state::LIGHT_THEME.store(on != 0, Relaxed);
}

#[no_mangle]
pub extern "C" fn reduced_motion(on: u32) {
    crate::state::REDUCED_MOTION.store(on != 0, Relaxed);
}
