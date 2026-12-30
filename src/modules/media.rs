//! System Media Transport Controls (SMTC) integration.
//!
//! All WinRT calls run on a dedicated worker thread so the UI thread never
//! blocks on `.join()`. The worker polls the current session, decodes album
//! art with WIC, and posts a message to the island window whenever something
//! the UI cares about changes.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Media::MediaPlaybackAutoRepeatMode;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Decoded album art: premultiplied BGRA pixels plus a vivid accent color.
#[derive(Debug)]
pub struct ArtImage {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
    pub accent: (u8, u8, u8),
    /// Unique id so the UI can cache the GPU bitmap.
    pub id: u64,
}

#[derive(Debug, Clone)]
pub struct MediaSnapshot {
    pub has_session: bool,
    pub source_app_id: String,
    pub source_name: String,
    pub session_count: usize,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub is_playing: bool,
    /// None when the player gives Windows no such control. Repeat: 0 off, 1 list, 2 this song.
    pub shuffle: Option<bool>,
    pub repeat: Option<u8>,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub captured_at: Instant,
    pub art: Option<Arc<ArtImage>>,
}

impl Default for MediaSnapshot {
    fn default() -> Self {
        Self {
            has_session: false,
            source_app_id: String::new(),
            source_name: String::new(),
            session_count: 0,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            is_playing: false,
            shuffle: None,
            repeat: None,
            position_secs: 0.0,
            duration_secs: 0.0,
            captured_at: Instant::now(),
            art: None,
        }
    }
}

impl MediaSnapshot {
    pub fn live_position_secs(&self) -> f64 {
        if !self.is_playing {
            return self.position_secs;
        }
        let elapsed = self.captured_at.elapsed().as_secs_f64();
        let pos = (self.position_secs + elapsed).max(0.0);
        if self.duration_secs > 0.0 {
            pos.min(self.duration_secs)
        } else {
            pos
        }
    }

    pub fn track_key(&self) -> String {
        format!("{}|{}|{}", self.title, self.artist, self.album)
    }

    /// True when there is a track with a title worth showing.
    pub fn has_track(&self) -> bool {
        self.has_session && !self.title.is_empty()
    }

    /// Accent color from the album art, if any.
    pub fn accent(&self) -> Option<(u8, u8, u8)> {
        self.art.as_ref().map(|a| a.accent)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum MediaCmd {
    TogglePlay,
    Next,
    Prev,
    Seek(f64),
    CycleSource,
    Shuffle(bool),
    Repeat(u8),
}

/// Handle owned by the UI thread.
pub struct MediaWorker {
    tx: Sender<MediaCmd>,
    rx: Receiver<MediaSnapshot>,
}

impl MediaWorker {
    /// Spawns the worker. `hwnd`/`msg` receive a `PostMessage` when a new snapshot is ready.
    pub fn spawn(hwnd: HWND, msg: u32) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<MediaCmd>();
        let (snap_tx, snap_rx) = mpsc::channel::<MediaSnapshot>();
        let hwnd_raw = hwnd.0 as isize;
        std::thread::Builder::new()
            .name("inkpill-media".into())
            .spawn(move || worker_main(cmd_rx, snap_tx, hwnd_raw, msg))
            .ok();
        Self {
            tx: cmd_tx,
            rx: snap_rx,
        }
    }

    pub fn send(&self, cmd: MediaCmd) {
        let _ = self.tx.send(cmd);
    }

    /// Returns the newest pending snapshot, if any.
    pub fn latest(&self) -> Option<MediaSnapshot> {
        let mut out = None;
        while let Ok(s) = self.rx.try_recv() {
            out = Some(s);
        }
        out
    }
}

/// Maps an AppUserModelID to a short, human-friendly player name.
pub fn friendly_source(aumid: &str) -> String {
    let l = aumid.to_ascii_lowercase();
    let known = [
        ("spotify", "Spotify"),
        ("msedge", "Edge"),
        ("chrome", "Chrome"),
        ("firefox", "Firefox"),
        ("308046b0af4a39cb", "Firefox"),
        ("vivaldi", "Vivaldi"),
        ("brave", "Brave"),
        ("opera", "Opera"),
        ("zunemusic", "Media Player"),
        ("zunevideo", "Movies & TV"),
        ("potplayer", "PotPlayer"),
        ("vlc", "VLC"),
        ("applemusic", "Apple Music"),
        ("itunes", "iTunes"),
        ("tidal", "TIDAL"),
        ("deezer", "Deezer"),
        ("amazonmusic", "Amazon Music"),
        ("youtube", "YouTube Music"),
        ("foobar", "foobar2000"),
        ("musicbee", "MusicBee"),
        ("aimp", "AIMP"),
        ("discord", "Discord"),
    ];
    for (needle, name) in known {
        if l.contains(needle) {
            return name.to_string();
        }
    }
    // Fallback: "Publisher.App_hash!Entry" or "app.exe" -> "App"
    let tail = aumid.rsplit('!').next().unwrap_or(aumid);
    let base = tail.trim_end_matches(".exe").trim_end_matches(".EXE");
    let seg = base.rsplit('.').next().unwrap_or(base);
    let mut chars = seg.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => "Media".into(),
    }
}

/// Players that report a web page's title instead of clean song details.
fn is_browser(source: &str) -> bool {
    matches!(source, "Edge" | "Chrome" | "Firefox" | "Vivaldi" | "Brave" | "Opera")
}

/// "Artist - Song (Official Video)" by "ArtistVEVO" -> ("Song", "Artist").
fn clean_web_title(title: &str, artist: &str) -> (String, String) {
    const NOISE: [&str; 9] = ["official", "lyric", "music video", "audio", "visualizer", "visualiser", "remastered", " hd", "4k"];
    let noisy = |s: &str| {
        let l = format!(" {}", s.to_ascii_lowercase());
        NOISE.iter().any(|n| l.contains(n))
    };
    let mut t = title.trim().to_string();
    let mut was_song = false;
    // Drop "(...)" and "[...]" groups that only describe the upload.
    for (open, close) in [('(', ')'), ('[', ']')] {
        let mut from = 0;
        while let Some(a) = t[from..].find(open).map(|i| i + from) {
            let Some(b) = t[a..].find(close).map(|i| i + a) else { break };
            if noisy(&t[a + 1..b]) {
                t.replace_range(a..b + 1, "");
                was_song = true;
            } else {
                from = b + 1;
            }
        }
    }
    if let Some((head, tail)) = t.clone().split_once(" | ") {
        if noisy(tail) {
            t = head.to_string();
            was_song = true;
        }
    }
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut who = artist.trim().trim_end_matches(" - Topic").to_string();
    if let Some(a) = who.strip_suffix("VEVO") {
        who = a.trim().to_string();
    }
    let key = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    if let Some((left, right)) = t.split_once(" - ").or_else(|| t.split_once(" – ")) {
        let (l, w) = (key(left), key(&who));
        let same = !w.is_empty() && !l.is_empty() && (l.contains(&w) || w.contains(&l));
        // Uploaded by someone else, but clearly a music video: trust the title over the channel.
        if (same || was_song) && !right.trim().is_empty() && !left.trim().is_empty() {
            return (right.trim().to_string(), left.trim().to_string());
        }
    }
    if t.is_empty() { (title.trim().to_string(), who) } else { (t, who) }
}

fn preferred_path() -> std::path::PathBuf {
    crate::config::app_data_dir().join("preferred_player.txt")
}

struct WorkerState {
    mgr: Option<GlobalSystemMediaTransportControlsSessionManager>,
    mgr_retry_at: Instant,
    /// AUMID chosen via "cycle source"; `None` follows the system's current session.
    pinned_source: Option<String>,
    /// The player last chosen that way, remembered between runs: it wins whenever it is playing.
    preferred: Option<String>,
    wic: Option<IWICImagingFactory>,
    art_key: String,
    art: Option<Arc<ArtImage>>,
    art_attempts: u32,
    next_art_id: u64,
}

/// Off-screen measurements need the same song every time: `INKPILL_SONG=1` plays one that makes no
/// sound, in place of the user's own. The real players are still read, as they would be.
fn test_song() -> Option<MediaSnapshot> {
    use std::sync::OnceLock;
    static SONG: OnceLock<Option<(Instant, Arc<ArtImage>)>> = OnceLock::new();
    const LEN: f64 = 600.0;
    let (t0, art) = SONG
        .get_or_init(|| {
            std::env::var_os("INKPILL_OFFSCREEN").and(std::env::var_os("INKPILL_SONG"))?;
            let px = |i: u32| [90 + (i % 96) as u8, 60, 220 - (i / 96) as u8, 255];
            let bgra = (0..96 * 96).flat_map(px).collect();
            Some((Instant::now(), Arc::new(ArtImage { w: 96, h: 96, bgra, accent: (214, 96, 140), id: u64::MAX })))
        })
        .as_ref()?;
    Some(MediaSnapshot {
        has_session: true,
        source_app_id: "test".into(),
        source_name: "Player".into(),
        session_count: 1,
        title: "Paper Boats".into(),
        artist: "Nobody".into(),
        is_playing: true,
        position_secs: t0.elapsed().as_secs_f64() % LEN,
        duration_secs: LEN,
        art: Some(art.clone()),
        ..Default::default()
    })
}

fn worker_main(cmd_rx: Receiver<MediaCmd>, snap_tx: Sender<MediaSnapshot>, hwnd_raw: isize, msg: u32) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut st = WorkerState {
        mgr: None,
        mgr_retry_at: Instant::now(),
        pinned_source: None,
        preferred: std::fs::read_to_string(preferred_path()).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        wic: unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() },
        art_key: String::new(),
        art: None,
        art_attempts: 0,
        next_art_id: 1,
    };
    let mut last_sent: Option<MediaSnapshot> = None;
    let notify = |snap: &MediaSnapshot| {
        let _ = snap_tx.send(snap.clone());
        unsafe {
            let _ = PostMessageW(
                Some(HWND(hwnd_raw as *mut _)),
                msg,
                WPARAM(0),
                LPARAM(0),
            );
        }
    };

    loop {
        let playing = last_sent.as_ref().map(|s| s.is_playing).unwrap_or(false);
        let interval = if playing {
            Duration::from_millis(350)
        } else {
            Duration::from_millis(1000)
        };
        let mut force = false;
        match cmd_rx.recv_timeout(interval) {
            Ok(cmd) => {
                st.run_cmd(cmd);
                force = true;
                // Give the player a moment to apply the change before re-reading.
                std::thread::sleep(Duration::from_millis(120));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        let snap = st.read_snapshot();
        let snap = test_song().unwrap_or(snap);
        let changed = match &last_sent {
            None => true,
            Some(prev) => {
                prev.has_session != snap.has_session
                    || prev.title != snap.title
                    || prev.artist != snap.artist
                    || prev.album != snap.album
                    || prev.is_playing != snap.is_playing
                    || prev.shuffle != snap.shuffle
                    || prev.repeat != snap.repeat
                    || prev.source_app_id != snap.source_app_id
                    || prev.session_count != snap.session_count
                    || (prev.duration_secs - snap.duration_secs).abs() > 0.5
                    // Tight drift check: the player's clock is re-read every poll, so stalls,
                    // buffering and stale post-track-change positions self-correct (lyrics stay in sync).
                    || (prev.live_position_secs() - snap.position_secs).abs() > 0.22
                    || prev.art.as_ref().map(|a| a.id) != snap.art.as_ref().map(|a| a.id)
            }
        };
        if changed || force {
            notify(&snap);
            last_sent = Some(snap);
        }
    }
}

fn filetime_now_ticks() -> i64 {
    unsafe {
        let ft = GetSystemTimeAsFileTime();
        ((ft.dwHighDateTime as i64) << 32) | (ft.dwLowDateTime as i64)
    }
}

impl WorkerState {
    fn manager(&mut self) -> Option<GlobalSystemMediaTransportControlsSessionManager> {
        if self.mgr.is_none() && Instant::now() >= self.mgr_retry_at {
            self.mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .and_then(|op| op.join())
                .ok();
            if self.mgr.is_none() {
                self.mgr_retry_at = Instant::now() + Duration::from_secs(5);
            }
        }
        self.mgr.clone()
    }

    fn all_sessions(&mut self) -> Vec<GlobalSystemMediaTransportControlsSession> {
        let Some(mgr) = self.manager() else {
            return Vec::new();
        };
        let Ok(list) = mgr.GetSessions() else {
            // The manager can go stale (e.g. explorer restart); rebuild next time.
            self.mgr = None;
            return Vec::new();
        };
        let n = list.Size().unwrap_or(0);
        (0..n).filter_map(|i| list.GetAt(i).ok()).collect()
    }

    fn active_session(&mut self) -> (Option<GlobalSystemMediaTransportControlsSession>, usize) {
        let sessions = self.all_sessions();
        let count = sessions.len();
        if count == 0 {
            return (None, 0);
        }
        if let Some(pinned) = &self.pinned_source {
            if let Some(s) = sessions.iter().find(|s| {
                s.SourceAppUserModelId()
                    .map(|h| h == *pinned)
                    .unwrap_or(false)
            }) {
                return (Some(s.clone()), count);
            }
            self.pinned_source = None;
        }
        let current = self.mgr.as_ref().and_then(|m| m.GetCurrentSession().ok());
        // Prefer the system's current session, but if it is paused while another plays, follow the music.
        let is_playing = |s: &GlobalSystemMediaTransportControlsSession| {
            s.GetPlaybackInfo()
                .and_then(|i| i.PlaybackStatus())
                .map(|p| p == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                .unwrap_or(false)
        };
        let preferred = self.preferred.as_ref().and_then(|p| {
            sessions.iter().find(|s| s.SourceAppUserModelId().map(|h| h == *p).unwrap_or(false)).cloned()
        });
        if preferred.as_ref().is_some_and(is_playing) {
            return (preferred, count);
        }
        if let Some(cur) = &current {
            if is_playing(cur) {
                return (current, count);
            }
        }
        if let Some(p) = sessions.iter().find(|s| is_playing(s)) {
            return (Some(p.clone()), count);
        }
        (preferred.or(current).or_else(|| sessions.first().cloned()), count)
    }

    fn run_cmd(&mut self, cmd: MediaCmd) {
        if let MediaCmd::CycleSource = cmd {
            let sessions = self.all_sessions();
            if sessions.len() > 1 {
                let ids: Vec<String> = sessions
                    .iter()
                    .map(|s| {
                        s.SourceAppUserModelId()
                            .map(|h| h.to_string())
                            .unwrap_or_default()
                    })
                    .collect();
                let (cur, _) = self.active_session();
                let cur_id = cur
                    .and_then(|s| s.SourceAppUserModelId().ok())
                    .map(|h| h.to_string())
                    .unwrap_or_default();
                let idx = ids.iter().position(|i| *i == cur_id).unwrap_or(0);
                self.pinned_source = Some(ids[(idx + 1) % ids.len()].clone());
                self.preferred = self.pinned_source.clone();
                let _ = std::fs::write(preferred_path(), self.preferred.as_deref().unwrap_or(""));
            }
            return;
        }
        let (session, _) = self.active_session();
        let Some(s) = session else {
            return;
        };
        let _ = match cmd {
            MediaCmd::TogglePlay => s.TryTogglePlayPauseAsync().and_then(|op| op.join()),
            MediaCmd::Next => s.TrySkipNextAsync().and_then(|op| op.join()),
            MediaCmd::Prev => s.TrySkipPreviousAsync().and_then(|op| op.join()),
            MediaCmd::Seek(secs) => {
                let ticks = (secs.max(0.0) * 10_000_000.0) as i64;
                s.TryChangePlaybackPositionAsync(ticks)
                    .and_then(|op| op.join())
            }
            MediaCmd::Shuffle(on) => s.TryChangeShuffleActiveAsync(on).and_then(|op| op.join()),
            MediaCmd::Repeat(m) => {
                let mode = match m {
                    0 => MediaPlaybackAutoRepeatMode::None,
                    1 => MediaPlaybackAutoRepeatMode::List,
                    _ => MediaPlaybackAutoRepeatMode::Track,
                };
                s.TryChangeAutoRepeatModeAsync(mode).and_then(|op| op.join())
            }
            MediaCmd::CycleSource => Ok(true),
        };
    }

    fn read_snapshot(&mut self) -> MediaSnapshot {
        let (session, count) = self.active_session();
        let Some(session) = session else {
            self.art = None;
            self.art_key.clear();
            return MediaSnapshot::default();
        };
        let source_app_id = session
            .SourceAppUserModelId()
            .map(|h| h.to_string())
            .unwrap_or_default();
        let mut snap = MediaSnapshot {
            has_session: true,
            source_name: friendly_source(&source_app_id),
            source_app_id,
            session_count: count,
            captured_at: Instant::now(),
            ..Default::default()
        };

        let props = session
            .TryGetMediaPropertiesAsync()
            .and_then(|op| op.join())
            .ok();
        if let Some(p) = &props {
            snap.title = p.Title().map(|h| h.to_string()).unwrap_or_default();
            snap.artist = p.Artist().map(|h| h.to_string()).unwrap_or_default();
            snap.album = p.AlbumTitle().map(|h| h.to_string()).unwrap_or_default();
            if snap.artist.is_empty() {
                snap.artist = p.AlbumArtist().map(|h| h.to_string()).unwrap_or_default();
            }
            if is_browser(&snap.source_name) {
                (snap.title, snap.artist) = clean_web_title(&snap.title, &snap.artist);
            }
        }
        if let Ok(info) = session.GetPlaybackInfo() {
            if let Ok(status) = info.PlaybackStatus() {
                snap.is_playing =
                    status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
            }
            if let Ok(can) = info.Controls() {
                if can.IsShuffleEnabled().unwrap_or(false) {
                    snap.shuffle = Some(info.IsShuffleActive().and_then(|r| r.Value()).unwrap_or(false));
                }
                if can.IsRepeatEnabled().unwrap_or(false) {
                    snap.repeat = Some(match info.AutoRepeatMode().and_then(|r| r.Value()) {
                        Ok(MediaPlaybackAutoRepeatMode::List) => 1,
                        Ok(MediaPlaybackAutoRepeatMode::Track) => 2,
                        _ => 0,
                    });
                }
            }
        }
        if let Ok(tl) = session.GetTimelineProperties() {
            let start = tl.StartTime().map(|t| t.Duration).unwrap_or(0);
            let end = tl.EndTime().map(|t| t.Duration).unwrap_or(0);
            let mut pos = tl.Position().map(|t| t.Duration).unwrap_or(0) - start;
            snap.duration_secs = ((end - start).max(0) as f64) / 10_000_000.0;
            // Players only report position occasionally; extrapolate from the report time.
            if snap.is_playing {
                if let Ok(updated) = tl.LastUpdatedTime() {
                    let delta = filetime_now_ticks() - updated.UniversalTime;
                    if delta > 0 && delta < 6 * 3600 * 10_000_000 {
                        pos += delta;
                    }
                }
            }
            let mut p = (pos.max(0) as f64) / 10_000_000.0;
            if snap.duration_secs > 0.0 {
                p = p.min(snap.duration_secs);
            }
            snap.position_secs = p;
        }

        // Album art: decode once per track, retrying a few polls because players
        // often publish the thumbnail slightly after the title.
        let key = snap.track_key();
        if key != self.art_key {
            self.art_key = key;
            self.art = None;
            self.art_attempts = 0;
        }
        if self.art.is_none() && self.art_attempts < 6 && !snap.title.is_empty() {
            self.art_attempts += 1;
            if let Some(p) = &props {
                self.art = self.decode_thumbnail(p).map(Arc::new);
            }
        }
        snap.art = self.art.clone();
        snap
    }

    fn decode_thumbnail(
        &mut self,
        props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
    ) -> Option<ArtImage> {
        let reference = props.Thumbnail().ok()?;
        let stream = reference.OpenReadAsync().ok()?.join().ok()?;
        let size = stream.Size().ok()?;
        if size == 0 || size > 16 * 1024 * 1024 {
            return None;
        }
        let reader = DataReader::CreateDataReader(&stream).ok()?;
        let loaded = reader.LoadAsync(size as u32).ok()?.join().ok()?;
        let mut bytes = vec![0u8; loaded as usize];
        reader.ReadBytes(&mut bytes).ok()?;
        let wic = self.wic.as_ref()?;
        let (w, h, bgra) = decode_image(wic, &bytes, 200)?;
        let accent = accent_color(&bgra);
        let id = self.next_art_id;
        self.next_art_id += 1;
        Some(ArtImage {
            w,
            h,
            bgra,
            accent,
            id,
        })
    }
}

/// Decodes an encoded image into premultiplied BGRA, scaled to fit within `max_dim`.
pub fn decode_image(wic: &IWICImagingFactory, bytes: &[u8], max_dim: u32) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = wic
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut sw, mut sh) = (0u32, 0u32);
        frame.GetSize(&mut sw, &mut sh).ok()?;
        if sw == 0 || sh == 0 {
            return None;
        }
        let scale = (max_dim as f32 / sw.max(sh) as f32).min(1.0);
        let w = ((sw as f32 * scale).round() as u32).max(1);
        let h = ((sh as f32 * scale).round() as u32).max(1);
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, w, h, WICBitmapInterpolationModeFant)
            .ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;
        let stride = w * 4;
        let mut buf = vec![0u8; (stride * h) as usize];
        conv.CopyPixels(std::ptr::null(), stride, &mut buf).ok()?;
        Some((w, h, buf))
    }
}

/// Picks a vivid, readable accent color from BGRA pixels (saturation-weighted average).
pub fn accent_color(bgra: &[u8]) -> (u8, u8, u8) {
    let (mut r, mut g, mut b, mut wsum) = (0f64, 0f64, 0f64, 0f64);
    for px in bgra.as_chunks::<4>().0.iter().step_by(3) {
        let (pb, pg, pr) = (px[0] as f64, px[1] as f64, px[2] as f64);
        let mx = pr.max(pg).max(pb);
        let mn = pr.min(pg).min(pb);
        if mx < 24.0 {
            continue;
        }
        let sat = (mx - mn) / mx;
        let w = 0.05 + sat * sat * (mx / 255.0);
        r += pr * w;
        g += pg * w;
        b += pb * w;
        wsum += w;
    }
    if wsum <= 0.0 {
        return (180, 190, 210);
    }
    let (mut r, mut g, mut b) = (r / wsum, g / wsum, b / wsum);
    // Lift to a minimum brightness so the accent reads on the black island.
    let mx = r.max(g).max(b).max(1.0);
    if mx < 200.0 {
        let k = 200.0 / mx;
        r *= k;
        g *= k;
        b *= k;
    }
    (
        r.clamp(0.0, 255.0) as u8,
        g.clamp(0.0, 255.0) as u8,
        b.clamp(0.0, 255.0) as u8,
    )
}

#[cfg(test)]
mod live_tests {
    /// Which players on this PC offer shuffle and repeat to Windows. Only reads.
    #[test]
    #[ignore = "reads the running players"]
    fn modes_live() {
        use super::*;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|op| op.join()).unwrap();
        for s in mgr.GetSessions().unwrap() {
            let info = s.GetPlaybackInfo().unwrap();
            let c = info.Controls().unwrap();
            println!(
                "{}: shuffle {:?} (now {:?}), repeat {:?} (now {:?})",
                s.SourceAppUserModelId().unwrap(),
                c.IsShuffleEnabled(),
                info.IsShuffleActive().and_then(|r| r.Value()),
                c.IsRepeatEnabled(),
                info.AutoRepeatMode().and_then(|r| r.Value())
            );
        }
    }
}

#[cfg(test)]
mod web_title_tests {
    use super::clean_web_title;

    #[test]
    fn songs_lose_the_upload_noise() {
        let c = |t: &str, a: &str| clean_web_title(t, a);
        let ok = |t: &str, a: &str| (t.to_string(), a.to_string());
        assert_eq!(c("Eminem - Mockingbird [Official Music Video]", "EminemVEVO"), ok("Mockingbird", "Eminem"));
        assert_eq!(c("Kids (Lyrics)", "MGMT - Topic"), ok("Kids", "MGMT"));
        assert_eq!(c("Daft Punk - One More Time (Official Audio)", "SomeFan42"), ok("One More Time", "Daft Punk"));
        assert_eq!(c("Song (feat. Someone)", "Band"), ok("Song (feat. Someone)", "Band"));
    }

    #[test]
    fn other_videos_stay_as_they_are() {
        let (t, a) = clean_web_title("Rust in 100 Seconds - a tour", "Fireship");
        assert_eq!((t.as_str(), a.as_str()), ("Rust in 100 Seconds - a tour", "Fireship"));
        for t in ["", "(official", "()[]", "[официальный] – ", "日本語 - (4K)"] {
            let _ = clean_web_title(t, "x");
        }
    }
}
