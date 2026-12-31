use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use windows::core::{s, w, BOOL, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, COLORREF, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateBitmap, CreateDIBSection, CreateRectRgn, DeleteObject, GetMonitorInfoW, MonitorFromPoint,
    ScreenToClient, SetWindowRgn, ValidateRect, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTOPRIMARY, RGN_OR,
};
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, RemoveClipboardFormatListener,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{OleInitialize, RegisterDragDrop, RevokeDragDrop};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, Sleep, TerminateProcess};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, ReleaseCapture, SetCapture, TrackMouseEvent, UnregisterHotKey,
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_UP, GetKeyState,
    VK_RETURN, VK_SPACE,
};
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, SHQueryUserNotificationState, Shell_NotifyIconW,
    HDROP, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    QUNS_PRESENTATION_MODE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, FindWindowW, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetMessageW, GetWindowLongPtrW, GetWindowRect, KillTimer, LoadCursorW, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetCursor, SetForegroundWindow, SetLayeredWindowAttributes, LWA_ALPHA,
    SetTimer, SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TrackPopupMenu, TranslateMessage, EVENT_SYSTEM_FOREGROUND, GWL_EXSTYLE, GWL_STYLE, HICON,
    HTCLIENT, HTTRANSPARENT, HWND_TOPMOST, ICONINFO, IDC_ARROW, IDC_HAND, MA_ACTIVATE,
    MA_NOACTIVATE, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WA_INACTIVE,
    WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WINEVENT_OUTOFCONTEXT, WM_ACTIVATE, WM_APP, WM_CHAR,
    WM_CLIPBOARDUPDATE, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_DROPFILES, WM_HOTKEY, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_NULL, WM_PAINT,
    WM_POWERBROADCAST, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER, WNDCLASSEXW, WS_CAPTION,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetQueueStatus, IsWindow, QS_INPUT, WM_CAPTURECHANGED,
};

const WM_MOUSELEAVE: u32 = 0x02A3;

use crate::config::{AppConfig, Flag, IslandStyle, Pick};
use crate::modules::activity::{self, Activity, ActivityKind, Live, LiveInfo, Running, Stage};
use crate::modules::audio::{looks_like_headphones, AppAudioSession, AudioController};
use crate::modules::brightness::{BrightnessState, BrightnessWorker};
use crate::modules::clipboard::{read_clipboard_text, ClipboardHistory};
use crate::modules::command::{self, CmdKind, Command};
use crate::modules::bluetooth::{self, BtDevice};
use crate::modules::devices::{self, DeviceEvent, DeviceMonitor};
use crate::modules::discord::{DiscordController, DiscordVoiceState};
use crate::modules::downloads::DownloadWatcher;
use crate::modules::lyrics::{
    active_line_index, fetch_lyrics_async, LyricsResult,
};
use crate::modules::media::{MediaCmd, MediaSnapshot, MediaWorker};
use crate::modules::notifications::ToastFeed;
use crate::modules::privacy::{sensors_in_use, SensorUse};
use crate::modules::screenshot::{
    clipboard_has_only_image, read_clipboard_image, screenshots_dir, ClipImage,
};
use crate::modules::search::open_google_search;
use crate::modules::shelf::FileShelf;
use crate::modules::shortcuts::ShortcutManager;
use crate::modules::slots::Slot;
use crate::modules::spotify::SpotifyController;
use crate::modules::stopwatch::Stopwatch;
use crate::modules::system_events::{power_info, SysEvent, SystemEventMonitor};
use crate::modules::tasks::{TaskFilter, TaskItem, TaskManager};
use crate::modules::timer::TimerState;
use crate::modules::updater::{UpStatus, Updater};
use crate::modules::water::WaterTracker;
use crate::os::d2d::D2dRenderer;
use crate::state::{ExpandedTab, FocusMode, IslandState, IslandStateMachine, PeekKind};
use crate::ui::shell::{
    draw_game_bar, draw_settings_window, draw_shell, expanded_height_for, lyric_ticker_active, ShellData,
    UiAction, UiHitMap, SLIDER_APP, SLIDER_BRIGHTNESS, SLIDER_DC_IN, SLIDER_DC_OUT, SLIDER_DC_USER,
    SLIDER_SEEK, SLIDER_SRC, SLIDER_VOLUME,
};
use crate::ui::theme::rgba;

const TIMER_ANIM_ID: usize = 1;
const TIMER_SLOW_ID: usize = 2;
const TIMER_FAST_ID: usize = 3;
const TIMER_AMBIENT_ID: usize = 4;
/// One-shot retry for worker messages dropped by the borrow guard (modal menu loop).
const TIMER_REPLAY_ID: usize = 5;
/// Re-reads the clipboard image when the copying app still held the clipboard open.
const TIMER_CLIP_RETRY_ID: usize = 6;
/// Runs only while the island has stepped aside for the window beneath it.
const TIMER_ASIDE_ID: usize = 7;
/// One-shot: the pointer has rested on an icon long enough to show its name.
const TIMER_TIP_ID: usize = 8;
const TIP_DELAY_MS: u32 = 450;
static MISSED_MEDIA: AtomicBool = AtomicBool::new(false);
static MISSED_DOWNLOADS: AtomicBool = AtomicBool::new(false);
static MISSED_DEVICES: AtomicBool = AtomicBool::new(false);
static MISSED_BRIGHT: AtomicBool = AtomicBool::new(false);
static MISSED_RATES: AtomicBool = AtomicBool::new(false);
static MISSED_UPDATE: AtomicBool = AtomicBool::new(false);
thread_local! {
    /// USB events parsed while the window state was borrowed (the raw lparam is only valid inside the call).
    static MISSED_USB: RefCell<Vec<DeviceEvent>> = const { RefCell::new(Vec::new()) };
}
/// How long the album accent takes to cross-fade when the track changes.
const ACCENT_FADE_SECS: f32 = 0.6;
/// Duration of the title / cover swap when the track or player changes.
const SWAP_SECS: f32 = 0.5;
/// Accent when nothing is playing (matches `theme::SKY`).
const DEFAULT_ACCENT: (u8, u8, u8) = (77, 171, 255);
const HOTKEY_TOGGLE_HIDE: i32 = 1;
const HOTKEY_SEARCH: i32 = 2;
const HOTKEY_EXPAND: i32 = 3;
const HOTKEY_PREV_TAB: i32 = 4;
const HOTKEY_NEXT_TAB: i32 = 5;
/// Opt-in extras (`Flag::MediaKeys`).
const HOTKEY_PLAY: i32 = 6;
const HOTKEY_MUTE: i32 = 7;
const HOTKEY_FOCUS: i32 = 8;
const HOTKEY_MIC: i32 = 9;
const ALL_HOTKEYS: std::ops::RangeInclusive<i32> = HOTKEY_TOGGLE_HIDE..=HOTKEY_MIC;

/// (Re)registers the global shortcuts. Returns the ones another app already holds, one bit per
/// action. `None` for `hwnd` ties them to the calling thread.
fn register_hotkeys(hwnd: Option<HWND>, cfg: &AppConfig) -> u16 {
    use crate::hotkeys::{active, combo, ACTIONS, ALT, CTRL, SHIFT, WIN};
    use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_SHIFT, MOD_WIN};
    unregister_hotkeys(hwnd);
    let mut taken = 0;
    for i in (0..ACTIONS.len()).filter(|i| active(cfg, *i)) {
        let c = combo(cfg, i);
        let mut m = MOD_NOREPEAT;
        for (bit, flag) in [(CTRL, MOD_CONTROL), (ALT, MOD_ALT), (SHIFT, MOD_SHIFT), (WIN, MOD_WIN)] {
            if c.mods & bit != 0 {
                m |= flag;
            }
        }
        if unsafe { RegisterHotKey(hwnd, i as i32 + 1, m, c.key as u32) }.is_err() {
            taken |= 1 << i;
        }
    }
    taken
}

fn unregister_hotkeys(hwnd: Option<HWND>) {
    for id in ALL_HOTKEYS {
        let _ = unsafe { UnregisterHotKey(hwnd, id) };
    }
}

#[cfg(test)]
mod hotkey_tests {
    use super::*;
    use crate::hotkeys::{Combo, ACTIONS, ALT, CTRL, SHIFT, WIN};

    #[test]
    fn a_shortcut_held_by_another_app_is_reported() {
        let mut cfg = AppConfig::default();
        let mods = CTRL | ALT | SHIFT | WIN;
        // Keys no keyboard has, so the test takes nothing from anyone.
        cfg.hotkeys = std::array::from_fn(|i| Some(Combo { mods, key: 0x7C + i as u16 }));
        let all = MOD_CONTROL | MOD_ALT | windows::Win32::UI::Input::KeyboardAndMouse::MOD_SHIFT | windows::Win32::UI::Input::KeyboardAndMouse::MOD_WIN;
        std::thread::spawn(move || unsafe {
            RegisterHotKey(None, 99, all, 0x7C + 2).unwrap();
            let taken = std::thread::scope(|s| s.spawn(|| {
                let t = register_hotkeys(None, &cfg);
                unregister_hotkeys(None);
                t
            }).join().unwrap());
            let _ = UnregisterHotKey(None, 99);
            assert_eq!(taken, 1 << 2);
            assert_eq!(register_hotkeys(None, &cfg), 0);
            unregister_hotkeys(None);
        })
        .join()
        .unwrap();
        assert_eq!(ACTIONS.len(), *ALL_HOTKEYS.end() as usize);
    }
}

const WM_TRAY: u32 = WM_APP + 1;
const WM_ANIM_TICK: u32 = WM_APP + 2;
const WM_MEDIA_UPDATE: u32 = WM_APP + 3;
const WM_BRIGHT_UPDATE: u32 = WM_APP + 4;
const WM_DRAG_ENTER: u32 = WM_APP + 5;
const WM_DRAG_LEAVE: u32 = WM_APP + 6;
const WM_DRAG_DROP: u32 = WM_APP + 7;
const WM_DOWNLOAD_DONE: u32 = WM_APP + 8;
const WM_DEVICES_UPDATE: u32 = WM_APP + 9;
/// Exchange rates finished loading: repaint so "20 usd to eur" can show its answer.
const WM_RATES_READY: u32 = WM_APP + 10;
const WM_UPDATE_STATE: u32 = WM_APP + 11;
const WM_LIVE_UPDATE: u32 = WM_APP + 12;
/// Master volume or mute changed (Core Audio callback).
const WM_VOLUME: u32 = WM_APP + 13;
/// New Windows notifications to mirror.
const WM_TOASTS: u32 = WM_APP + 14;
static MISSED_TOASTS: AtomicBool = AtomicBool::new(false);
/// A background job finished (see `jobs`); wparam 1 = only a repaint is needed.
const WM_JOB: u32 = WM_APP + 15;
static MISSED_JOB: AtomicBool = AtomicBool::new(false);
/// News from the hooks of an AI agent (see `agents`).
const WM_AGENTS: u32 = WM_APP + 16;
static MISSED_AGENTS: AtomicBool = AtomicBool::new(false);
/// The display layout changed while the window state was borrowed.
static MISSED_LAYOUT: AtomicBool = AtomicBool::new(false);
static MISSED_TASKBAR: AtomicBool = AtomicBool::new(false);
/// Last global shortcut pressed while the window state was borrowed (0 = none).
static MISSED_HOTKEY: AtomicU32 = AtomicU32::new(0);
static MISSED_LIVE: AtomicBool = AtomicBool::new(false);
const WM_DEVICECHANGE: u32 = 0x0219;

/// How far ahead of a lyric line the island starts resizing for it (seconds).
const LOOKAHEAD: f64 = 0.4;

const IDM_TOGGLE: usize = 1001;
const IDM_AUTOSTART: usize = 1002;
const IDM_HIDE: usize = 1003;
const IDM_PRIVACY: usize = 1006;
const IDM_EXIT: usize = 1008;
const IDM_SETTINGS: usize = 1009;

/// Extra canvas around the expanded panel (DIPs).
const CANVAS_PAD_W: f32 = 48.0;
const CANVAS_PAD_H: f32 = 24.0;

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static ACTIVE_WINDOW: RefCell<Option<Rc<RefCell<WindowInner>>>> = const { RefCell::new(None) };
}

struct Frame {
    art: Option<ID2D1Bitmap>,
    shot: Option<ID2D1Bitmap>,
    cmd: Option<Command>,
    discord: DiscordVoiceState,
    spotify: crate::modules::spotify::SpotifyState,
    update: crate::modules::updater::UpdateState,
}

struct WindowInner {
    hwnd: HWND,
    cfg: AppConfig,
    sm: IslandStateMachine,
    d2d: D2dRenderer,
    hits: UiHitMap,
    dpi: f32,
    mon_rect: RECT,
    /// Screen y the island hangs from (see `hang_from`).
    hang_y: i32,
    /// A taskbar that hides itself at the top of this monitor.
    top_bar: Option<HWND>,
    /// The window in front covers the whole monitor.
    over_fullscreen: bool,
    canvas_px: (i32, i32),
    last_region: (i32, i32, i32, i32),
    /// The part of the window the last frame drew.
    last_part: (i32, i32, i32, i32),
    /// The closed island without its moving parts, while only those move.
    rest: Option<resting::Rest>,
    rest_frame: u32,
    /// First run: the setup opens as soon as nothing covers the screen.
    setup_due: bool,
    /// Left / right edge of the region below the flared ears.
    last_body: (i32, i32),
    aside: step_aside::Aside,
    tuck: autohide::Tuck,
    /// Nothing is drawn because auto-hide put the island away.
    stowed: bool,
    game: game_bar::GameBar,
    agents: agents::Agents,
    questions: agents::Questions,
    /// The user's click on the bubble (see `activity::stage`).
    swap_live: Option<(Live, Live)>,
    last_badge: bool,
    /// Avatar slots drawn right of the island (widens the window region).
    last_slots: usize,
    visible: bool,
    anim_active: bool,
    ambient_active: bool,
    ambient_ms: u32,
    focused_input: Option<u8>,
    /// Window that had focus before a text box on the island took it.
    prev_foreground: HWND,
    drag_active: bool,
    sensors: SensorUse,
    /// Reminders that fired while hidden; shown when the island comes back.
    /// Collapsed width for the lyric ticker, sized once per song from its longest line.
    /// Line of the lyrics the island is currently sized for.
    ticker_idx: (Option<usize>, Option<usize>),
    clip_retries: u8,
    /// Volume of the app playing the media (refreshed while the Music tab is open).
    settings_page: u8,
    settings_scroll: usize,
    src_vol: Option<(f32, bool)>,
    src_vol_hold: Instant,
    stats: crate::modules::sysstats::StatsSampler,
    glide: Option<Glide>,
    /// A self-posted animation frame is queued (vsync-paced loop; the timer is only a fallback).
    frame_pending: bool,
    /// A vsync-chained ambient frame is queued (used while a 60 fps ambient animation runs).
    ambient_chain: bool,
    ambient_posted: Instant,
    frame_posted_at: Instant,
    tracking_mouse: bool,
    tray_added: bool,
    tray_icon: HICON,
    win_event_hook: HWINEVENTHOOK,
    started: Instant,
    slow_ticks: u64,
    /// The last key pressed in Settings went into a shortcut; its character is ignored.
    key_eaten: bool,
    agenda_announced: crate::modules::agenda::Announced,
    drag: Option<(u8, u32)>,
    /// Button pressed on a shelf row (DIP position, index): moving far enough drags the file out.
    /// A press on a file or clip that may become a drag.
    shelf_press: Option<(f32, f32, UiAction)>,
    /// Button held on the resting island (see `input`).
    press: Option<input::Press>,
    /// `sm.peek_seq` last sounded and announced.
    peek_heard: u32,
    rain_warned: Option<Instant>,
    /// Header tab being pressed: (tab, start x, dragging yet). Dragging reorders the tabs.
    tab_press: Option<(ExpandedTab, f32, bool)>,
    /// Standalone Settings window (see `settings_win`).
    settings_hwnd: Option<HWND>,
    settings_d2d: Option<D2dRenderer>,
    settings_hits: UiHitMap,
    /// Full-screen lyrics (see `lyrics_win`).
    big_hwnd: Option<HWND>,
    big_d2d: Option<D2dRenderer>,
    big_hits: UiHitMap,
    /// `--perf`: frames, their total and longest time, and when counting began.
    perf: Option<(u32, Duration, Duration, Instant)>,
    /// Frames that drew all of the island, and how long they took.
    perf_whole: (u32, Duration),
    seek_preview: Option<f32>,
    pending_surrogate: Option<u16>,
    scroll: usize,
    scroll2: usize,
    autostart: bool,

    media: MediaWorker,
    audio: AudioController,
    brightness: BrightnessWorker,
    bright_state: BrightnessState,
    bright_seen: bool,
    bright_suppress_until: Instant,
    discord: DiscordController,
    spotify: SpotifyController,
    spotify_synced: bool,
    updater: Updater,
    update_announced: String,
    downloads: DownloadWatcher,
    live: crate::modules::live::LiveFeed,
    live_info: LiveInfo,
    toasts: ToastFeed,
    /// Until then what Windows says about the radios is older than the user's last click.
    radio_hold: Instant,
    /// The Controls tab was open a second ago.
    quick_open: bool,
    last_download: Option<String>,
    /// Thumbnail of the last clipboard image (fingerprint, pixels) and its device bitmap.
    shot_thumb: Option<(u64, ClipImage)>,
    shot_cache: Option<(u64, u32, ID2D1Bitmap)>,
    sys_events: SystemEventMonitor,
    tasks: TaskManager,
    timer: TimerState,
    /// One-shot countdown (Focus tab → Timer), separate from the Pomodoro so neither disturbs the other.
    quick: TimerState,
    stopwatch: Stopwatch,
    focus_mode: FocusMode,
    devices: DeviceMonitor,
    bt_devices: Vec<BtDevice>,
    last_usb: Option<(DeviceEvent, Instant)>,
    /// Album accent cross-fade: colour we started from, colour we are heading to, and when it began.
    accent_from: (u8, u8, u8),
    last_media_accent: Option<(u8, u8, u8)>,
    accent_to: (u8, u8, u8),
    accent_t0: Instant,
    shortcuts: ShortcutManager,
    shelf: FileShelf,
    clipboard: ClipboardHistory,
    water: WaterTracker,

    media_snap: MediaSnapshot,
    art_cache: Option<(u64, u32, ID2D1Bitmap)>,
    /// Outgoing cover + when it started fading out (cross-fade on track / player change).
    prev_art: Option<ID2D1Bitmap>,
    art_swap_t0: Instant,
    /// Task just ticked off: (id, when) drives the check "pop" in the Tasks tab.
    task_pop: Option<(u64, Instant)>,
    /// Outgoing title/artist text and when the swap began.
    prev_title: String,
    prev_artist: String,
    swap_t0: Instant,
    swap_key: String,
    lyrics_res: LyricsResult,
    lyrics_tx: Sender<LyricsResult>,
    lyrics_rx: Receiver<LyricsResult>,
    last_track_key: String,
    show_lyrics: bool,
    show_lists: bool,
    master_vol: f32,
    master_muted: bool,
    vol_suppress_until: Instant,
    app_sessions: Vec<AppAudioSession>,
    search_text: String,
    /// Search box of the clipboard list.
    clip_find: String,
    /// The page for the phone, while it is up.
    phone: Option<crate::modules::phone::Page>,
    /// Rows of the Settings window for the search, collected at the first frame after it opens.
    find_rows: Option<Vec<crate::modules::finder::SettingRow>>,
    task_input: String,
    app_input: String,
    task_filter: TaskFilter,
}

/// A width change driven by the clock (or the song position) instead of a spring, so the
/// island resizes in lock-step with the text sliding in.
struct Glide {
    from: f32,
    to: f32,
    kind: GlideKind,
}

enum GlideKind {
    /// Follows a lyric line's own slide-in (same 0.38 s ease-out, keyed to the song position).
    Line { time: f64 },
    /// Follows a wall-clock ease-out starting at `t0`.
    Timed { t0: Instant, dur: f32 },
}

mod actions;
mod agents;
mod autohide;
mod displays;
mod events;
mod find;
mod game_bar;
mod input;
mod lyrics_win;
mod proc;
mod settings_win;
mod step_aside;
mod tray;
mod quick;
mod resting;
mod width;

use proc::{win_event_proc, wndproc};
use tray::{carry_over_autostart, is_autostart_enabled, make_app_icon, play_chime, toggle_autostart};

pub struct IslandWindow;

impl IslandWindow {
    pub fn run() -> windows::core::Result<()> {
        // Single instance: a second launch just exits.
        let _mutex =
            unsafe { CreateMutexW(None, true, w!("Local\\Inkpill.SingleInstance"))? };
        let second = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        // INKPILL_MULTI=1 lets a development build run beside the installed one.
        if second && std::env::var_os("INKPILL_MULTI").is_none() && another_instance_has_window() {
            return Ok(());
        }
        if std::env::var_os("INKPILL_MULTI").is_none() {
            carry_over_autostart();
        }
        unsafe {
            // Windows 10 1703 and later; looked up so that older ones can still start Inkpill.
            type SetDpi = unsafe extern "system" fn(DPI_AWARENESS_CONTEXT) -> BOOL;
            if let Some(f) = crate::os::system_fn(w!("user32.dll"), s!("SetProcessDpiAwarenessContext")) {
                let f = std::mem::transmute::<unsafe extern "system" fn() -> isize, SetDpi>(f);
                let _ = f(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            }
            // OLE (not just COM) so the window can be a drag-and-drop target.
            let _ = OleInitialize(None);
            TASKBAR_CREATED.store(
                RegisterWindowMessageW(w!("TaskbarCreated")),
                Ordering::Relaxed,
            );
        }

        let cfg = AppConfig::load();
        cfg.apply_globals();
        let cfg_show_lyrics = cfg.show_lyrics;
        let mut sm = IslandStateMachine::new(&cfg);
        sm.set_tab_order(&cfg.tab_order);
        let hinst = unsafe { GetModuleHandleW(None)? };
        let tray_icon = make_app_icon();
        let class_name = w!("InkpillWindow");
        unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wndproc),
                hInstance: hinst.into(),
                hIcon: tray_icon,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);
        }

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                class_name,
                w!("Inkpill"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(hinst.into()),
                None,
            )?
        };

        unsafe {
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            // Layered so the island can fade and turn click-through (see `step_aside`).
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            if cfg.exclude_from_capture {
                let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            }
            DragAcceptFiles(hwnd, true);
            let _ = RegisterDragDrop(
                hwnd,
                &crate::os::drop::DropTarget::create(
                    hwnd,
                    WM_DRAG_ENTER,
                    WM_DRAG_LEAVE,
                    WM_DRAG_DROP,
                ),
            );
            let _ = AddClipboardFormatListener(hwnd);
        }

        let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32;
        let d2d = D2dRenderer::new(hwnd, 1, 1, dpi)?;
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };

        let audio = AudioController::new(hwnd, WM_VOLUME);
        let (master_vol, master_muted) = audio.get_master_volume();
        let discord = DiscordController::new(&cfg);
        discord.start();
        let spotify = SpotifyController::new();
        spotify.start();
        let updater = Updater::new(hwnd, WM_UPDATE_STATE, cfg.auto_update);
        updater.start_auto();
        let (lyrics_tx, lyrics_rx) = mpsc::channel();
        let mut timer = TimerState::default();
        timer.configure(cfg.pomodoro_focus_mins, cfg.pomodoro_short_break_mins);
        let now = Instant::now();
        let toasts = ToastFeed::spawn(hwnd, WM_TOASTS, cfg.on(Flag::MirrorToasts));
        updater.set_beta(cfg.on(Flag::BetaUpdates));

        let inner = Rc::new(RefCell::new(WindowInner {
            hwnd,
            cfg,
            sm,
            d2d,
            hits: UiHitMap::default(),
            dpi,
            mon_rect: RECT::default(),
            hang_y: 0,
            top_bar: None,
            over_fullscreen: false,
            canvas_px: (1, 1),
            last_region: (0, 0, 0, 0),
            last_part: (0, 0, 0, 0),
            rest: None,
            rest_frame: 0,
            setup_due: false,
            last_body: (0, 0),
            aside: Default::default(),
            tuck: Default::default(),
            stowed: false,
            game: Default::default(),
            agents: Default::default(),
            questions: Default::default(),
            swap_live: None,
            last_badge: false,
            last_slots: 0,
            visible: false,
            anim_active: false,
            ambient_active: false,
            ambient_ms: 33,
            focused_input: None,
            prev_foreground: HWND::default(),
            drag_active: false,
            sensors: SensorUse::default(),
            ticker_idx: (None, None),
            clip_retries: 0,
            settings_page: 0,
            settings_scroll: 0,
            src_vol: None,
            src_vol_hold: Instant::now(),
            stats: Default::default(),
            glide: None,
            frame_pending: false,
            ambient_chain: false,
            ambient_posted: Instant::now(),
            frame_posted_at: now,
            tracking_mouse: false,
            tray_added: false,
            tray_icon,
            win_event_hook: hook,
            started: now,
            slow_ticks: 0,
            key_eaten: false,
            agenda_announced: Vec::new(),
            drag: None,
            shelf_press: None,
            press: None,
            peek_heard: 0,
            rain_warned: None,
            tab_press: None,
            settings_hwnd: None,
            settings_d2d: None,
            settings_hits: UiHitMap::default(),
            big_hwnd: None,
            big_d2d: None,
            big_hits: UiHitMap::default(),
            perf: std::env::args().any(|a| a == "--perf").then_some((0, Duration::ZERO, Duration::ZERO, now)),
            perf_whole: Default::default(),
            seek_preview: None,
            pending_surrogate: None,
            scroll: 0,
            scroll2: 0,
            autostart: is_autostart_enabled(),
            media: MediaWorker::spawn(hwnd, WM_MEDIA_UPDATE),
            audio,
            brightness: BrightnessWorker::spawn(hwnd, WM_BRIGHT_UPDATE),
            bright_state: BrightnessState::default(),
            bright_seen: false,
            bright_suppress_until: now,
            discord,
            spotify,
            spotify_synced: false,
            updater,
            update_announced: String::new(),
            downloads: DownloadWatcher::spawn(hwnd, WM_DOWNLOAD_DONE),
            live: crate::modules::live::LiveFeed::spawn(hwnd, WM_LIVE_UPDATE),
            live_info: LiveInfo { monitors: monitor_rects().len(), ..Default::default() },
            toasts,
            radio_hold: Instant::now(),
            quick_open: false,
            last_download: None,
            shot_thumb: None,
            shot_cache: None,
            sys_events: SystemEventMonitor::new(),
            tasks: TaskManager::load(),
            timer,
            quick: TimerState::new_quick(),
            stopwatch: Stopwatch::default(),
            focus_mode: FocusMode::Pomodoro,
            devices: DeviceMonitor::spawn(hwnd, WM_DEVICES_UPDATE),
            bt_devices: Vec::new(),
            last_usb: None,
            last_media_accent: None,
            accent_from: DEFAULT_ACCENT,
            accent_to: DEFAULT_ACCENT,
            accent_t0: now,
            shortcuts: ShortcutManager::load(),
            shelf: FileShelf::load(),
            clipboard: ClipboardHistory::load(),
            water: WaterTracker::load(),
            media_snap: MediaSnapshot::default(),
            art_cache: None,
            prev_art: None,
            art_swap_t0: Instant::now() - Duration::from_secs(10),
            task_pop: None,
            prev_title: String::new(),
            prev_artist: String::new(),
            swap_t0: Instant::now() - Duration::from_secs(10),
            swap_key: String::new(),
            lyrics_res: LyricsResult::default(),
            lyrics_tx,
            lyrics_rx,
            last_track_key: String::new(),
            show_lyrics: cfg_show_lyrics,
            show_lists: false,
            master_vol,
            master_muted,
            vol_suppress_until: now,
            app_sessions: Vec::new(),
            search_text: String::new(),
            clip_find: String::new(),
            phone: None,
            find_rows: None,
            task_input: String::new(),
            app_input: String::new(),
            task_filter: TaskFilter::Today,
        }));

        ACTIVE_WINDOW.with(|slot| *slot.borrow_mut() = Some(inner.clone()));

        unsafe {
            inner.borrow_mut().bind_hotkeys();
            SetTimer(Some(hwnd), TIMER_SLOW_ID, 1000, None);
            SetTimer(Some(hwnd), TIMER_FAST_ID, 100, None);
        }
        devices::register_usb_notifications(hwnd);

        {
            let mut w = inner.borrow_mut();
            w.add_tray_icon();
            w.relayout();
            w.start_agents();
            w.start_questions();
            // Respect a fullscreen app that is already running at launch.
            w.check_fullscreen();
            w.paint();
        }

        let mut msg = MSG::default();
        unsafe {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            // Worker threads can sit in blocking WinRT/WMI/COM calls, which made a
            // normal exit hang with the window gone and the single-instance mutex
            // still held (so relaunching did nothing). State is saved as it
            // changes, so end the process outright.
            let _ = TerminateProcess(GetCurrentProcess(), 0);
        }
        Ok(())
    }
}

/// `INKPILL_OFFSCREEN=1` (tests): the real app, but its windows sit far off every display, never
/// take the keyboard and add no tray icon.
fn offscreen() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("INKPILL_OFFSCREEN").is_some())
}

/// Gives a window of ours the keyboard.
fn take_foreground(hwnd: HWND) {
    if !offscreen() {
        unsafe {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// True when a live Inkpill window exists. A leftover process that holds the
/// mutex but has no window (e.g. one stuck shutting down) does not count.
fn another_instance_has_window() -> bool {
    for _ in 0..20 {
        if unsafe { FindWindowW(w!("InkpillWindow"), PCWSTR::null()) }
            .is_ok_and(|h| !h.is_invalid())
        {
            return true;
        }
        unsafe { Sleep(100) };
    }
    false
}

impl WindowInner {
    /// Is (px, py) (DIPs) on the visible island shape?
    fn settings_share_path() -> Option<std::path::PathBuf> {
        std::env::var_os("USERPROFILE").map(|u| {
            std::path::PathBuf::from(u)
                .join("Desktop")
                .join("inkpill-settings.json")
        })
    }

    fn pointer_on_island(&self, px: f32, py: f32) -> bool {
        let (cw, _) = self.canvas_dip();
        let w = self.sm.width.value;
        let x = (cw - w) * 0.5;
        let y = self.sm.top_offset.value;
        let h = self.sm.height.value;
        px >= x && px <= x + w && py >= 0.0 && py <= y + h + 1.0
    }

    fn size_factor(&self) -> f32 {
        [0.88, 1.0, 1.15][self.cfg.ui_size.min(2) as usize]
    }

    fn scale(&self) -> f32 {
        self.dpi / 96.0 * self.size_factor()
    }

    fn canvas_dip(&self) -> (f32, f32) {
        (
            self.cfg.expanded_width + CANVAS_PAD_W,
            self.cfg.expanded_height + 216.0 + self.cfg.top_margin_px + CANVAS_PAD_H,
        )
    }

    /// The display picked in Settings, or the main one while that is not connected.
    fn chosen_monitor(&self) -> RECT {
        let n = self.cfg.pick(Pick::Monitor) as usize;
        if n >= displays::FOLLOW {
            return displays::under_pointer().unwrap_or_else(primary_monitor_rect);
        }
        n.checked_sub(1).and_then(|i| monitor_rects().get(i).copied()).unwrap_or_else(primary_monitor_rect)
    }

    /// Positions and sizes the window for the chosen monitor and current DPI.
    fn relayout(&mut self) {
        self.mon_rect = self.chosen_monitor();
        self.over_fullscreen = self.foreground_is_fullscreen();
        self.top_bar = hidden_top_bar(self.mon_rect);
        self.hang_y = self.hang_now();
        let (cw, ch) = self.canvas_dip();
        let s = self.scale();
        let pw = (cw * s).ceil() as i32;
        let ph = (ch * s).ceil() as i32;
        self.canvas_px = (pw, ph);
        let x = if offscreen() { -30_000 } else { self.left_on(self.mon_rect, pw) };
        // Never climb over a fullscreen app.
        let (above, keep) = if self.over_fullscreen { (None, SWP_NOZORDER) } else { (Some(HWND_TOPMOST), Default::default()) };
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                above,
                x,
                self.hang_y,
                pw,
                ph,
                SWP_NOACTIVATE | keep,
            );
        }
        // Moving onto a monitor with other scaling sends WM_DPICHANGED from inside
        // SetWindowPos, which the borrow guard drops: pick the new DPI up here.
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as f32;
        if (dpi - self.dpi).abs() > 0.5 {
            self.dpi = dpi;
            return self.relayout();
        }
        self.d2d
            .resize(pw as u32, ph as u32, self.dpi * self.size_factor());
        self.last_region = (0, 0, 0, 0);
    }

    /// Left edge of a `pw` wide window on display `m`, at the position picked in Settings.
    fn left_on(&self, m: RECT, pw: i32) -> i32 {
        let mon_w = m.right - m.left;
        let shift = match self.cfg.h_position {
            1 => -(mon_w as f32 * 0.3) as i32,
            2 => (mon_w as f32 * 0.3) as i32,
            _ => 0,
        };
        (m.left + (mon_w - pw) / 2 + shift).clamp(m.left, (m.right - pw).max(m.left))
    }

    /// Who has the closed island and who the bubble beside it.
    fn stage(&self) -> Stage {
        let r = Running::now(&self.live_info, &self.media_snap, &self.timer, &self.quick, &self.stopwatch);
        activity::stage(&r, self.swap_live)
    }

    fn hang_now(&self) -> i32 {
        let bar = self.top_bar.and_then(|h| {
            let mut r = RECT::default();
            unsafe { GetWindowRect(h, &mut r) }.is_ok().then_some(r)
        });
        hang_from(self.mon_rect, work_top(self.mon_rect), bar, self.over_fullscreen)
    }

    /// Moves the island along when a taskbar at the top appears, hides or goes away.
    fn follow_taskbar(&mut self) {
        let y = self.hang_now();
        if y == self.hang_y {
            return;
        }
        self.hang_y = y;
        unsafe {
            let mut r = RECT::default();
            if GetWindowRect(self.hwnd, &mut r).is_ok() {
                let _ = SetWindowPos(self.hwnd, None, r.left, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
    }

    fn set_anim_timer(&mut self, active: bool) {
        if active == self.anim_active {
            return;
        }
        self.anim_active = active;
        unsafe {
            if active {
                timeBeginPeriod(1);
                SetTimer(Some(self.hwnd), TIMER_ANIM_ID, 16, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_ANIM_ID);
                timeEndPeriod(1);
            }
        }
    }

    /// Runs a ~30 fps timer only while something on screen is animating ambiently.
    fn update_ambient(&mut self) {
        let playing = self.media_snap.is_playing && self.media_snap.has_track();
        let stage = self.stage();
        let ticker = stage.main == Some(Live::Music) && lyric_ticker_active(&self.lyrics_res, self.show_lyrics, playing);
        let speakers_fading = self.last_slots > 0
            && self.cfg.speaker_mode == 1
            && crate::ui::shell::speaker_fading(&self.cfg, &self.discord.snapshot());
        let need = self.visible
            && (speakers_fading
                || self.accent_settling()
                || self.swapping()
                || (self.sm.state == IslandState::Expanded
                    && self.sm.active_tab == ExpandedTab::Tasks
                    && self.task_pop_state().is_some())
                || match self.sm.state {
                    IslandState::Collapsed => {
                        let moves = matches!(stage.main, Some(Live::Music | Live::Call | Live::Job | Live::Download))
                            || matches!(stage.side, Some(Live::Job | Live::Download));
                        moves && self.cfg.style != IslandStyle::Minimal && !self.sm.tucked
                    }
                    IslandState::Peek => self
                        .sm
                        .peek
                        .as_ref()
                        .map(|p| match p.kind {
                            PeekKind::Media => true,
                            // Only this one counts down.
                            PeekKind::Ask(_) => self.live_info.agents.ask.is_some(),
                            _ => false,
                        })
                        .unwrap_or(false),
                    IslandState::Expanded => match self.sm.active_tab {
                        ExpandedTab::Media | ExpandedTab::Today => {
                            playing || self.seek_preview.is_some()
                        }
                        ExpandedTab::Water => true,
                        ExpandedTab::Shelf => self.drag_active,
                        // The stopwatch shows hundredths of a second.
                        ExpandedTab::Timer => {
                            self.focus_mode == FocusMode::Stopwatch && self.stopwatch.running
                        }
                        _ => false,
                    },
                    IslandState::Hidden => false,
                });
        // 60 fps while the collapsed lyric ticker is up so line slides look smooth.
        let ms = if need
            && (self.swapping()
                || self.task_pop_state().is_some()
                || (self.sm.state == IslandState::Collapsed
                    && ticker
                    && (self.glide.is_some()
                        || resting::line_sliding(
                            &self.lyrics_res.synced,
                            self.media_snap.live_position_secs(),
                        ))))
        {
            16
        } else if self.sm.asking().is_some() {
            // Only the time left moves.
            100
        } else if self.sm.state == IslandState::Collapsed
            && !ticker
        {
            // Only the little bars or a ring move.
            66
        } else {
            33
        };
        if need != self.ambient_active || (need && ms != self.ambient_ms) {
            self.ambient_active = need;
            self.ambient_ms = ms;
            unsafe {
                if need {
                    SetTimer(Some(self.hwnd), TIMER_AMBIENT_ID, ms, None);
                } else {
                    let _ = KillTimer(Some(self.hwnd), TIMER_AMBIENT_ID);
                }
            }
        }
    }

    /// Clips the window to the island so everything outside it is click-through.
    fn update_region(&mut self, badge: bool) {
        let (cw, _) = self.canvas_dip();
        let s = self.scale();
        // A glide keeps the room it began with: every new region costs the system some work.
        let from = self.glide.as_ref().map_or(0.0, |g| g.from);
        let w = self.sm.width.value.max(self.sm.width.target).max(from);
        let h = self.sm.height.value.max(self.sm.height.target);
        // The minimal bar draws neither badge nor avatars: don't reserve (click-blocking) room.
        let minimal = (self.cfg.style == IslandStyle::Minimal || self.sm.is_line(&self.cfg))
            && self.sm.state == IslandState::Collapsed;
        let ear = if minimal { 6.0 } else { 12.0 };
        // Room for the mute / deafen badge on the left.
        let badge = badge && !minimal;
        let slots = if minimal { 0 } else { self.last_slots };
        let left_ear = if badge { 44.0 } else { ear };
        let px_l = |v: f32| (v * s).floor() as i32;
        let px_r = |v: f32| (v * s).ceil() as i32;
        let (left, right) = ((cw - w) * 0.5, (cw + w) * 0.5);
        // Room for the speaker avatars on the right.
        let bubble = !minimal && self.sm.state != IslandState::Expanded && self.sm.bubble.value.max(self.sm.bubble.target) > 0.0;
        let right_ear = if slots > 0 {
            ear + 6.0 + slots as f32 * crate::ui::shell::SPEAKER_SLOT
        } else {
            ear
        } + if bubble { crate::ui::shell::BUBBLE } else { 0.0 };
        let mut r = (
            px_l(left - left_ear).max(0),
            0,
            px_r(right + right_ear).min(self.canvas_px.0),
            px_r(self.sm.top_offset.value + h + 2.0).clamp(0, self.canvas_px.1),
        );
        // At rest the flared ears only exist in the top few pixels; below them the region hugs
        // the body so clicks beside the island reach whatever is there.
        let mut body = (
            if badge { r.0 } else { px_l(left - 1.0).max(0) },
            if slots > 0 || bubble { r.2 } else { px_r(right + 1.0).min(self.canvas_px.0) },
        );
        // While springs run, only ever grow the region: resizing it every frame makes
        // the window flicker. It snaps to the exact size once everything settles.
        if self.anim_active && self.last_region != (0, 0, 0, 0) {
            let l = self.last_region;
            r = (r.0.min(l.0), 0, r.2.max(l.2), r.3.max(l.3));
            body = (r.0, r.2);
        }
        if r != self.last_region || body != self.last_body {
            self.last_region = r;
            self.last_body = body;
            unsafe {
                let rgn = CreateRectRgn(body.0, r.1, body.1, r.3);
                let ears = CreateRectRgn(r.0, r.1, r.2, px_r(16.0).min(r.3));
                CombineRgn(Some(rgn), Some(rgn), Some(ears), RGN_OR);
                let _ = DeleteObject(HGDIOBJ(ears.0));
                let _ = SetWindowRgn(self.hwnd, Some(rgn), false);
            }
        }
    }

    fn handle_media_update(&mut self) {
        let Some(snap) = self.media.latest() else {
            return;
        };
        // Off-screen tests of the resting island don't want the user's music.
        if offscreen() && std::env::var_os("INKPILL_NO_MEDIA").is_some() {
            return;
        }
        let key = snap.track_key();
        if snap.has_track() && key != self.last_track_key {
            self.last_track_key = key.clone();
            crate::modules::lyrics::apply_song_offset(&key, self.cfg.lyric_offset_ms);
            self.lyrics_res = LyricsResult {
                track_key: key.clone(),
                loading: true,
                ..Default::default()
            };
            fetch_lyrics_async(
                snap.title.clone(),
                snap.artist.clone(),
                snap.album.clone(),
                snap.duration_secs,
                self.lyrics_tx.clone(),
            );
        }
        // Track or player changed: slide/cross-fade the old text and cover out instead of popping a peek.
        let swap_key = format!("{}|{}", snap.source_app_id, key);
        if snap.has_track() && swap_key != self.swap_key {
            if self.media_snap.has_track() {
                self.prev_title = self.media_snap.title.clone();
                self.prev_artist = self.media_snap.artist.clone();
                self.swap_t0 = Instant::now();
            }
            self.swap_key = swap_key;
        }
        self.sync_accent(snap.accent());
        self.media_snap = snap;
        self.drain_lyrics();
        self.update_live_width();
        self.tick();
        self.paint();
        self.update_ambient();
    }

    /// Starts a cross-fade when the cover colour changes (new track, or its art arriving late).
    fn sync_accent(&mut self, target_in: Option<(u8, u8, u8)>) {
        let target = match self.cfg.accent_theme {
            1 => (77, 171, 255),
            2 => (160, 120, 255),
            3 => (255, 92, 138),
            4 => (48, 232, 160),
            5 => (255, 196, 46),
            6 => {
                let c = self.cfg.accent_custom;
                ((c >> 16) as u8, (c >> 8) as u8, c as u8)
            }
            _ => target_in.unwrap_or(DEFAULT_ACCENT),
        };
        self.last_media_accent = target_in;
        if target != self.accent_to {
            self.accent_from = self.accent_rgb();
            self.accent_to = target;
            self.accent_t0 = Instant::now();
        }
    }

    fn swap_progress(&self) -> f32 {
        (self.swap_t0.elapsed().as_secs_f32() / SWAP_SECS).clamp(0.0, 1.0)
    }

    fn art_swap_progress(&self) -> f32 {
        (self.art_swap_t0.elapsed().as_secs_f32() / SWAP_SECS).clamp(0.0, 1.0)
    }

    /// (task id, 0..1 progress) while the completion pop plays.
    fn task_pop_state(&self) -> Option<(u64, f32)> {
        let (id, t0) = self.task_pop?;
        let p = t0.elapsed().as_secs_f32() / 0.45;
        (p < 1.0).then_some((id, p))
    }

    fn swapping(&self) -> bool {
        self.swap_progress() < 1.0 || self.art_swap_progress() < 1.0
    }

    fn accent_settling(&self) -> bool {
        self.accent_from != self.accent_to
            && self.accent_t0.elapsed().as_secs_f32() < ACCENT_FADE_SECS
    }

    /// The accent right now, part-way through any cross-fade (smoothstep).
    fn accent_rgb(&self) -> (u8, u8, u8) {
        let t = (self.accent_t0.elapsed().as_secs_f32() / ACCENT_FADE_SECS).clamp(0.0, 1.0);
        let e = t * t * (3.0 - 2.0 * t);
        let ch = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * e).round() as u8;
        let (f, to) = (self.accent_from, self.accent_to);
        (ch(f.0, to.0), ch(f.1, to.1), ch(f.2, to.2))
    }

    fn drain_lyrics(&mut self) {
        while let Ok(res) = self.lyrics_rx.try_recv() {
            if res.track_key == self.last_track_key {
                self.lyrics_res = res;
                self.update_live_width();
            }
        }
    }

    fn art_bitmap(&mut self) -> Option<ID2D1Bitmap> {
        let art = self.media_snap.art.clone()?;
        let gen = self.d2d.generation.get();
        if let Some((id, g, bmp)) = &self.art_cache {
            if *id == art.id && *g == gen {
                return Some(bmp.clone());
            }
        }
        let bmp = self.d2d.create_bitmap(art.w, art.h, &art.bgra)?;
        if let Some((_, g, old)) = self.art_cache.take() {
            if g == gen {
                self.prev_art = Some(old);
                self.art_swap_t0 = Instant::now();
            }
        }
        self.art_cache = Some((art.id, gen, bmp.clone()));
        Some(bmp)
    }

    fn shot_bitmap(&mut self) -> Option<ID2D1Bitmap> {
        let (fp, img) = self.shot_thumb.as_ref()?;
        let gen = self.d2d.generation.get();
        if let Some((id, g, bmp)) = &self.shot_cache {
            if id == fp && *g == gen {
                return Some(bmp.clone());
            }
        }
        let bmp = self.d2d.create_bitmap(img.w, img.h, &img.bgra)?;
        self.shot_cache = Some((*fp, gen, bmp.clone()));
        Some(bmp)
    }

    /// A new image on the clipboard: show it in a peek with a Save button.
    fn on_clipboard_image(&mut self) {
        if !clipboard_has_only_image()
            || matches!(self.sm.state, IslandState::Expanded | IslandState::Hidden)
        {
            return;
        }
        let Some(img) = read_clipboard_image(self.hwnd) else {
            // The copying app often still has the clipboard open at WM_CLIPBOARDUPDATE.
            if self.clip_retries < 8 {
                self.clip_retries += 1;
                unsafe {
                    SetTimer(Some(self.hwnd), TIMER_CLIP_RETRY_ID, 120, None);
                }
            }
            return;
        };
        self.clip_retries = 0;
        let fp = img.fingerprint();
        if self.shot_thumb.as_ref().is_some_and(|(f, _)| *f == fp) {
            return;
        }
        let subtitle = format!("{} × {} · Save to keep it on the shelf", img.w, img.h);
        self.shot_thumb = Some((fp, img.thumbnail(96)));
        // Copied from the clipboard list: no news.
        if self.clipboard.has_image(fp) {
            return;
        }
        self.clipboard.add_image(self.hwnd, img);
        let cfg = self.cfg.clone();
        self.sm
            .show_peek(PeekKind::Image, "Image copied", subtitle, &cfg);
        self.tick();
        self.paint();
    }

    fn save_clipboard_image(&mut self) {
        let cfg = self.cfg.clone();
        let Some(img) = read_clipboard_image(self.hwnd) else {
            self.sm.collapse(&cfg);
            return;
        };
        let stamp = crate::util::local_now();
        let name = format!(
            "Screenshot {:04}-{:02}-{:02} {:02}{:02}{:02}.png",
            stamp.wYear, stamp.wMonth, stamp.wDay, stamp.wHour, stamp.wMinute, stamp.wSecond
        );
        let path = screenshots_dir().join(name);
        if img.save_png(&path).is_ok() {
            let p = path.to_string_lossy().into_owned();
            self.shelf.add_paths(std::slice::from_ref(&p));
            self.last_download = Some(p);
            let folder = path
                .parent()
                .and_then(|d| d.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.sm.collapse(&cfg);
            self.sm.show_peek(
                PeekKind::Download,
                format!("Saved to {folder}"),
                "Added to the shelf · drag it anywhere",
                &cfg,
            );
        } else {
            self.sm.collapse(&cfg);
        }
    }

    fn set_visible(&mut self, vis: bool) {
        if vis == self.visible {
            return;
        }
        self.visible = vis;
        unsafe {
            let _ = ShowWindow(self.hwnd, if vis { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
        if !vis {
            self.set_anim_timer(false);
        }
        self.update_ambient();
    }

    /// Copies of what other threads own, taken once per frame.
    fn frame(&mut self) -> Frame {
        let (art, shot) = (self.art_bitmap(), self.shot_bitmap());
        // Home search doubles as a command bar (maths, units, currency, timers, "open …").
        let cmd: Option<Command> = if self.sm.state == IslandState::Expanded
            && self.sm.active_tab == ExpandedTab::Today
            && !self.search_text.is_empty()
        {
            command::parse(&self.search_text, &self.shortcuts.items)
        } else {
            None
        };
        if cmd.as_ref().is_some_and(|c| c.uses_rates) {
            crate::modules::rates::ensure_fresh(self.hwnd.0 as isize, WM_RATES_READY);
        }
        Frame {
            art,
            shot,
            cmd,
            discord: self.discord.snapshot(),
            spotify: self.spotify.snapshot(),
            update: self.updater.snapshot(),
        }
    }

    fn shell_data<'a>(&'a self, f: &'a Frame, tasks: &'a [&'a TaskItem]) -> ShellData<'a> {
        let (ar, ag, ab) = self.accent_rgb();
        let art_swap = self.art_swap_progress();
        let open = self.tasks.open_count();
        ShellData {
            live: &self.live_info,
            stage: self.stage(),
            anim_t: self.started.elapsed().as_secs_f32(),
            still: None,
            media: &self.media_snap,
            art: f.art.as_ref(),
            shot: f.shot.as_ref(),
            lyrics: &self.lyrics_res,
            show_lyrics: self.show_lyrics,
            show_lists: self.show_lists,
            sp_ctl: self.spotify_source(),
            src_vol: self.src_vol,
            settings_page: self.settings_page,
            prev_art: self.prev_art.as_ref().filter(|_| art_swap < 1.0),
            art_swap,
            prev_title: &self.prev_title,
            prev_artist: &self.prev_artist,
            swap: self.swap_progress(),
            seek_preview: self.seek_preview,
            master_vol: self.master_vol,
            master_muted: self.master_muted,
            brightness: self.bright_state,
            app_sessions: &self.app_sessions,
            discord: &f.discord,
            spotify: &f.spotify,
            update: &f.update,
            search_text: &self.search_text,
            clip_find: &self.clip_find,
            task_input: &self.task_input,
            app_input: &self.app_input,
            focused_input: self.focused_input,
            task_filter: self.task_filter,
            tasks,
            open_tasks: open,
            done_tasks: self.tasks.items.len() - open,
            next_task: self.tasks.next_due(),
            timer: &self.timer,
            quick: &self.quick,
            stopwatch: &self.stopwatch,
            focus_mode: self.focus_mode,
            command: f.cmd.as_ref(),
            accent: rgba(ar, ag, ab, 1.0),
            shortcuts: &self.shortcuts.items,
            shelf: &self.shelf.items,
            clips: &self.clipboard.entries,
            water: &self.water.state,
            power: power_info(),
            autostart: self.autostart,
            scroll: self.scroll,
            scroll2: self.scroll2,
            drag_active: self.drag_active,
            sensors: self.sensors,
            sys: self.stats.last,
            sys_hist: &self.stats.hist,
            top_proc: self.stats.top.clone(),
            bt_devices: &self.bt_devices,
            task_pop: self.task_pop_state(),
        }
    }

    fn paint(&mut self) {
        if self.sm.state == IslandState::Hidden {
            if self.game.on {
                self.paint_game_bar();
            } else {
                self.set_visible(false);
            }
            return;
        }
        if self.sm.is_away(&self.cfg) {
            self.stowed = true;
            self.set_visible(false);
            return;
        }
        let began = Instant::now();
        self.apply_glide();
        let f = self.frame();
        // One snapshot for both the clip region and the draw, so the badge is never clipped.
        self.last_badge = crate::ui::shell::voice_badge_visible(&self.cfg, &f.discord);
        self.last_slots = crate::ui::shell::speaker_slots(&self.cfg, &f.discord);
        self.update_region(self.last_badge);
        // What the last frame drew outside of this one is wiped, or it would show again later.
        let (now, last) = (self.last_region, self.last_part);
        let part = (now.0.min(last.0), 0, now.2.max(last.2), now.3.max(last.3));
        self.last_part = now;
        if self.art_swap_progress() >= 1.0 {
            self.prev_art = None;
        }
        if self.draw_rest() {
            self.set_visible(true);
            self.count_frame(began, true);
            return;
        }
        // Only the Tasks tab lists tasks; skip the allocate+sort on every other frame.
        let tasks_tab =
            self.sm.state == IslandState::Expanded && self.sm.active_tab == ExpandedTab::Tasks;
        let filtered = if tasks_tab { self.tasks.filtered(self.task_filter) } else { Vec::new() };
        let mut hits = std::mem::take(&mut self.hits);
        let asked = hits.rest_w;
        let data = self.shell_data(&f, &filtered);
        self.d2d.begin_part(part);
        draw_shell(&self.d2d, &self.sm, &self.cfg, &data, self.canvas_dip().0, &mut hits);
        let rows = (self.focused_input == Some(0) && self.find_rows.is_none())
            .then(|| crate::ui::shell::settings_index(&self.d2d, &self.cfg, &data));
        let result = self.d2d.end_draw();
        drop(data);
        if rows.is_some() {
            self.find_rows = rows;
        }
        drop(filtered);
        let resize = (hits.rest_w - asked).abs() > 0.5;
        self.hits = hits;
        if resize {
            // The slots have something else to show now.
            self.update_live_width();
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_ANIM_TICK, WPARAM(4), LPARAM(0));
            }
        }
        if let Err(true) = result {
            // GPU device lost (sleep/driver reset): rebuild and draw again next tick.
            self.art_cache = None;
            if self.d2d.recreate() {
                unsafe {
                    let _ = PostMessageW(Some(self.hwnd), WM_ANIM_TICK, WPARAM(1), LPARAM(0));
                }
            }
        }
        self.set_visible(true);
        self.count_frame(began, true);
    }

    /// `whole`: was all of the island drawn?
    fn count_frame(&mut self, began: Instant, whole: bool) {
        let Some((n, total, worst, since)) = &mut self.perf else { return };
        let t = began.elapsed();
        *n += 1;
        self.perf_whole.0 += whole as u32;
        self.perf_whole.1 += if whole { t } else { Duration::ZERO };
        *total += t;
        *worst = t.max(*worst);
        if since.elapsed() >= Duration::from_secs(5) {
            let ms = |d: Duration| d.as_secs_f64() * 1000.0;
            crate::log::warn(&format!(
                "perf: {:?} {:.1} fps, frame {:.2} ms average, {:.2} ms longest; {:.1} fps whole, {:.2} ms each",
                self.sm.state,
                *n as f64 / since.elapsed().as_secs_f64(),
                ms(*total) / *n as f64,
                ms(*worst),
                self.perf_whole.0 as f64 / since.elapsed().as_secs_f64(),
                ms(self.perf_whole.1) / self.perf_whole.0.max(1) as f64
            ));
            self.perf_whole = Default::default();
            self.perf = Some((0, Duration::ZERO, Duration::ZERO, Instant::now()));
        }
    }

    /// One non-spring animation frame (lyric slides, track swaps, spectrum). At 60 fps the
    /// frames chain off the vsync-paced EndDraw like spring frames do, because a 16 ms
    /// WM_TIMER only fires every ~15.6/31 ms and made these animations judder.
    fn ambient_frame(&mut self) {
        self.ambient_chain = false;
        if !(self.visible && !self.anim_active && self.ambient_active) {
            return;
        }
        self.refresh_ticker_width();
        if self.rests() {
            let began = Instant::now();
            self.step_rest();
            self.count_frame(began, false);
        } else {
            self.paint();
        }
        // Switches between 30 and 60 fps around lyric line changes.
        self.update_ambient();
        let input_waiting = unsafe { (GetQueueStatus(QS_INPUT) >> 16) != 0 };
        if self.ambient_active && self.ambient_ms <= 16 && !input_waiting {
            self.ambient_chain = true;
            self.d2d.pace();
            self.ambient_posted = Instant::now();
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_ANIM_TICK, WPARAM(3), LPARAM(0));
            }
        }
    }

    /// Sounds and speaks a peek once, when it appears.
    fn notice_new_peek(&mut self) {
        if self.peek_heard == self.sm.peek_seq {
            return;
        }
        self.peek_heard = self.sm.peek_seq;
        let Some(p) = self.sm.peek.as_ref().filter(|p| !p.kind.is_hud()) else {
            return;
        };
        let mut words = format!("{}. {}", p.title, p.subtitle);
        if let PeekKind::DeviceLow(pct) = p.kind {
            words.push_str(&format!(", {pct}%"));
        }
        crate::os::accessibility::announce(self.hwnd, &words);
        // Reminders already have their own chime.
        let chimes = matches!(p.kind, PeekKind::Water | PeekKind::Task | PeekKind::Timer);
        if self.cfg.on(Flag::UiSounds) && !chimes {
            crate::os::sounds::peek();
        }
    }

    /// Height of the open island if this tab is as tall as its list.
    fn lists(&self, tab: ExpandedTab) -> Option<f32> {
        let lists = crate::ui::shell::Lists {
            live: &self.live_info,
            tasks: if tab == ExpandedTab::Tasks { self.tasks.filtered(self.task_filter).len() } else { 0 },
            files: self.shelf.items.len(),
            clips: self.clipboard.entries.len(),
            apps: self.app_sessions.len(),
            bluetooth: self.bt_devices.len(),
        };
        crate::ui::shell::list_height(&self.cfg, tab, &lists)
    }

    fn want_height(&self, tab: ExpandedTab) -> f32 {
        self.lists(tab).unwrap_or_else(|| {
            expanded_height_for(&self.cfg, tab, self.media_snap.has_session, self.drawer_open(), self.lists_open())
        })
    }

    fn tick(&mut self) {
        self.sm.focus_round = self.timer.running && !self.timer.is_break;
        self.notice_new_peek();
        if self.stowed && self.sm.state != IslandState::Hidden && !self.sm.is_away(&self.cfg) {
            // Frames only run while the window shows.
            self.stowed = false;
            self.set_visible(true);
        }
        let tab = self.sm.active_tab;
        let mut want_h = self.want_height(tab).max(self.search_height());
        if self.sm.hover_active && self.sm.state == IslandState::Expanded && self.lists(tab).is_some() {
            // A list never shrinks away from under the pointer.
            want_h = want_h.max(self.sm.expanded_h);
        }
        if (self.sm.expanded_h - want_h).abs() > 0.01 {
            let cfg = self.cfg.clone();
            self.sm.set_expanded_height(want_h, &cfg);
        }
        let out = self.sm.tick(&self.cfg);
        self.set_anim_timer(out.needs_timer && self.visible && self.sm.state != IslandState::Hidden);
        if out.needs_repaint {
            self.paint();
            // Posted messages are dequeued before input, so never chain while input
            // is waiting: the 16 ms timer carries the animation for that frame.
            let input_waiting = unsafe { (GetQueueStatus(QS_INPUT) >> 16) != 0 };
            if out.needs_timer
                && self.anim_active
                && self.visible
                && !self.frame_pending
                && !input_waiting
            {
                // EndDraw blocks on vsync, so chaining frames keeps a steady cadence
                // (WM_TIMER is low priority and jitters, which showed as stutter).
                self.d2d.pace();
                self.frame_pending = true;
                self.frame_posted_at = Instant::now();
                unsafe {
                    let _ = PostMessageW(Some(self.hwnd), WM_ANIM_TICK, WPARAM(2), LPARAM(0));
                }
            }
        }
        self.update_ambient();
        if !self.anim_active {
            // Spring finished: shrink the click-through region to the exact island.
            self.update_region(self.last_badge);
        }
    }

    fn set_smart_focus(&mut self, input_id: Option<u8>) {
        if self.focused_input == input_id {
            return;
        }
        self.focused_input = input_id;
        if input_id == Some(0) {
            self.open_search();
        }
        if input_id != Some(input::NAV) {
            self.hits.nav = None;
        }
        let enabled = input_id.is_some();
        self.sm.input_focused = enabled;
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED;
            if enabled {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, ex & !(WS_EX_NOACTIVATE.0 as isize));
                let _ = SetWindowPos(self.hwnd, None, 0, 0, 0, 0, flags);
                let fg = GetForegroundWindow();
                if fg != self.hwnd {
                    self.prev_foreground = fg;
                }
                take_foreground(self.hwnd);
            } else {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, ex | (WS_EX_NOACTIVATE.0 as isize));
                let _ = SetWindowPos(self.hwnd, None, 0, 0, 0, 0, flags | SWP_NOACTIVATE);
                // Esc / Enter: hand the keyboard back to the app the user was in
                // (only if we still own it; a click elsewhere already moved it).
                let prev = std::mem::take(&mut self.prev_foreground);
                if GetForegroundWindow() == self.hwnd
                    && !prev.is_invalid()
                    && IsWindow(Some(prev)).as_bool()
                {
                    let _ = SetForegroundWindow(prev);
                }
                if !self.sm.hover_active {
                    self.sm.arm_auto_collapse(Duration::from_millis(700));
                }
            }
        }
        self.tick();
        self.paint();
    }

    fn active_input_mut(&mut self) -> Option<&mut String> {
        match self.focused_input {
            Some(0) => Some(&mut self.search_text),
            Some(1) => Some(&mut self.task_input),
            Some(2) => Some(&mut self.app_input),
            Some(3) => Some(&mut self.clip_find),
            _ => None,
        }
    }

    fn foreground_is_fullscreen(&self) -> bool {
        unsafe {
            // Only presentation mode is trusted on its own: the BUSY / D3D states linger after a
            // game is minimised or alt-tabbed, which kept the island hidden on the desktop.
            if let Ok(state) = SHQueryUserNotificationState() {
                if state == QUNS_PRESENTATION_MODE {
                    return true;
                }
            }
            let fg = GetForegroundWindow();
            if fg.is_invalid() || fg == self.hwnd {
                return false;
            }
            let mut cls = [0u16; 64];
            let n = GetClassNameW(fg, &mut cls) as usize;
            let class = String::from_utf16_lossy(&cls[..n]);
            const SHELL: [&str; 9] = [
                "Progman",
                "WorkerW",
                "Shell_TrayWnd",
                "Shell_SecondaryTrayWnd",
                "Windows.UI.Core.CoreWindow",
                "XamlExplorerHostIslandWindow",
                "MultitaskingViewFrame",
                "ForegroundStaging",
                "TopLevelWindowForOverflowXamlIsland",
            ];
            if SHELL.contains(&class.as_str()) {
                return false;
            }
            // Maximized windows with a title bar are not fullscreen, even with an auto-hide taskbar.
            let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
            if style & WS_CAPTION.0 == WS_CAPTION.0 {
                return false;
            }
            let mut rc = RECT::default();
            let covers = GetWindowRect(fg, &mut rc).is_ok()
                && rc.left <= self.mon_rect.left
                && rc.top <= self.mon_rect.top
                && rc.right >= self.mon_rect.right
                && rc.bottom >= self.mon_rect.bottom;
            // Apps listed in fullscreen_allow.txt (video players, slides...) keep the island visible.
            if covers {
                if let (Some(exe), Ok(list)) = (
                    crate::util::window_exe_name(fg),
                    std::fs::read_to_string(crate::config::app_data_dir().join("fullscreen_allow.txt")),
                ) {
                    if crate::util::exe_listed(&list, &exe) {
                        return false;
                    }
                }
            }
            covers
        }
    }

    /// Registers the shortcuts and notes which are taken.
    fn bind_hotkeys(&mut self) {
        self.live_info.keys_taken = register_hotkeys(Some(self.hwnd), &self.cfg);
    }

    fn check_fullscreen(&mut self) {
        self.over_fullscreen = self.foreground_is_fullscreen();
        let fs = self.over_fullscreen && (self.cfg.hide_in_fullscreen || self.game_in_front());
        if !fs || !self.game_in_front() {
            self.end_game_bar();
        }
        let cfg = self.cfg.clone();
        let was = self.sm.state;
        self.sm.set_fullscreen_hidden(fs, &cfg);
        if self.sm.state == IslandState::Hidden {
            if self.focused_input.is_some() {
                self.set_smart_focus(None);
            }
            if !self.game.on {
                self.set_visible(false);
            }
        } else if was == IslandState::Hidden {
            self.tick();
            self.paint();
        }
    }

    /// Makes everything outside `cfg` follow it, after settings were reset or imported.
    fn apply_settings(&mut self) {
        self.cfg.apply_globals();
        self.cfg.save();
        self.apply_capture_exclusion();
        self.bind_hotkeys();
        self.mirror_toasts();
        self.updater.set_auto(self.cfg.auto_update);
        self.updater.set_beta(self.cfg.on(Flag::BetaUpdates));
        crate::modules::lyrics::set_lyric_lead_ms(self.cfg.lyric_offset_ms);
        self.timer.configure(self.cfg.pomodoro_focus_mins, self.cfg.pomodoro_short_break_mins);
        self.water.state.goal_ml = self.cfg.daily_goal_ml;
        self.water.save();
        self.show_lyrics = self.cfg.show_lyrics;
        self.reload_fonts();
        self.reload_renderer();
        let cfg = self.cfg.clone();
        self.sm.set_tab_order(&cfg.tab_order);
        self.sm.apply_targets(&cfg);
        self.relayout();
        let t = self.last_media_accent;
        self.sync_accent(t);
    }

    /// Switches between processor and graphics card (`Pick::Renderer`).
    fn reload_renderer(&mut self) {
        self.art_cache = None;
        self.prev_art = None;
        self.d2d.recreate();
        if let Some(d) = &mut self.settings_d2d {
            d.recreate();
        }
    }

    fn reload_fonts(&mut self) {
        self.d2d.reload_fonts();
        if let Some(d) = &mut self.settings_d2d {
            d.reload_fonts();
        }
    }

    fn toggle_privacy(&mut self) {
        self.cfg.exclude_from_capture = !self.cfg.exclude_from_capture;
        self.apply_capture_exclusion();
        self.cfg.save();
    }

    fn apply_capture_exclusion(&self) {
        unsafe {
            let _ = SetWindowDisplayAffinity(
                self.hwnd,
                if self.cfg.exclude_from_capture {
                    WDA_EXCLUDEFROMCAPTURE
                } else {
                    WDA_NONE
                },
            );
        }
    }

    fn apply_slider(&mut self, kind: u8, id: u32, ratio: f32, commit: bool) {
        let ratio = ratio.clamp(0.0, 1.0);
        match kind {
            SLIDER_SEEK => {
                if commit {
                    self.seek_preview = None;
                    if self.media_snap.duration_secs > 0.0 {
                        let secs = self.media_snap.duration_secs * ratio as f64;
                        self.media.send(MediaCmd::Seek(secs));
                        self.media_snap.position_secs = secs;
                        self.media_snap.captured_at = Instant::now();
                    }
                } else {
                    self.seek_preview = Some(ratio);
                }
            }
            SLIDER_VOLUME => {
                self.audio.set_master_volume(ratio);
                self.master_vol = ratio;
                if ratio > 0.0 {
                    self.master_muted = false;
                }
                self.vol_suppress_until = Instant::now() + Duration::from_millis(600);
            }
            SLIDER_BRIGHTNESS => {
                self.brightness.set(ratio);
                self.bright_state.level = ratio;
                self.bright_suppress_until = Instant::now() + Duration::from_millis(900);
            }
            SLIDER_SRC => {
                let app = self.media_snap.source_app_id.clone();
                if self.spotify_active() {
                    self.spotify.set_volume(ratio);
                } else {
                    self.audio.set_source_volume(&app, ratio);
                }
                self.src_vol = Some((ratio, false));
                self.src_vol_hold = Instant::now() + Duration::from_millis(500);
            }
            SLIDER_DC_IN => self.discord.set_input_volume(ratio * 100.0),
            SLIDER_DC_OUT => self.discord.set_output_volume(ratio * 200.0),
            SLIDER_DC_USER => {
                let users = self.discord.snapshot().users;
                if let Some(u) = users.get(id as usize) {
                    self.discord.set_user_volume(&u.id, ratio * 200.0);
                }
            }
            SLIDER_APP => {
                self.audio.set_app_volume(id, ratio);
                if let Some(s) = self.app_sessions.iter_mut().find(|s| s.pid == id) {
                    s.volume = ratio;
                }
            }
            _ => {}
        }
    }

    /// Moves `tab` along the header while it is dragged to pointer x (DIPs): it swaps places
    /// once the pointer passes the centre of the next visible neighbour.
    fn drag_tab(&mut self, tab: ExpandedTab, px: f32) {
        let tabs = ExpandedTab::visible_ordered(self.cfg.hidden_tabs, &self.cfg.tab_order);
        let Some(i) = tabs.iter().position(|t| *t == tab) else {
            return;
        };
        let centre = |t: ExpandedTab| {
            self.hits
                .buttons
                .iter()
                .find(|(_, a)| *a == UiAction::SelectTab(t))
                .map(|(r, _)| r.x + r.w * 0.5)
        };
        let swap_with = if i + 1 < tabs.len() && centre(tabs[i + 1]).is_some_and(|c| px > c) {
            Some(tabs[i + 1])
        } else if i > 0 && centre(tabs[i - 1]).is_some_and(|c| px < c) {
            Some(tabs[i - 1])
        } else {
            None
        };
        if let Some(other) = swap_with {
            let canon =
                |t: ExpandedTab| ExpandedTab::ALL.iter().position(|a| *a == t).unwrap_or(0) as u8;
            let (a, b) = (canon(tab), canon(other));
            let (pa, pb) = (
                self.cfg.tab_order.iter().position(|&v| v == a),
                self.cfg.tab_order.iter().position(|&v| v == b),
            );
            if let (Some(pa), Some(pb)) = (pa, pb) {
                self.cfg.tab_order.swap(pa, pb);
                let order = self.cfg.tab_order.clone();
                self.sm.set_tab_order(&order);
                self.paint();
            }
        }
    }

    /// Looks up which shelf files still exist, and their previews.
    fn check_shelf(&self) {
        let paths = self.shelf.items.iter().map(|i| i.path.clone()).collect();
        crate::modules::thumbs::refresh(paths, self.hwnd.0 as isize, WM_JOB);
    }

    fn select_tab(&mut self, tab: ExpandedTab) {
        // Tabs switched off in Settings stay unreachable (Home rings, reminders, wheel).
        if let Some(i) = ExpandedTab::ALL.iter().position(|t| *t == tab) {
            if i > 0 && self.cfg.hidden_tabs & (1 << i) != 0 {
                return;
            }
        }
        if self.sm.active_tab != tab || self.sm.state != IslandState::Expanded {
            self.clip_find.clear();
            self.live_info.shelf_menu = None;
            self.live_info.shelf_note = "";
        }
        if self.sm.active_tab != tab {
            self.scroll = 0;
            self.scroll2 = 0;
        }
        let cfg = self.cfg.clone();
        self.sm.expanded_h = self.want_height(tab);
        if self.sm.state != IslandState::Expanded && cfg.on(Flag::UiSounds) {
            crate::os::sounds::open();
        }
        self.hits.nav = None;
        self.sm.expand(tab, &cfg);
        if tab == ExpandedTab::Shelf {
            self.check_shelf();
        }
        if tab == ExpandedTab::HUD {
            self.live_info.quick.view = Default::default();
            self.app_sessions = self.audio.list_app_sessions();
            self.look_at_quick();
        }
        if tab == ExpandedTab::Alerts {
            self.live_info.toasts.unseen = false;
            self.sm.drop_toasts(|_| true);
        }
    }

    /// The countdown the Focus tab is controlling: the Pomodoro, or the one-shot timer.
    fn countdown_mut(&mut self) -> &mut TimerState {
        if self.focus_mode == FocusMode::Timer {
            &mut self.quick
        } else {
            &mut self.timer
        }
    }

    fn cleanup(&mut self) {
        self.set_anim_timer(false);
        self.discord.stop();
        self.spotify.stop();
        self.remove_tray_icon();
        crate::os::accessibility::shutdown(self.hwnd);
        unsafe {
            let _ = RemoveClipboardFormatListener(self.hwnd);
            let _ = RevokeDragDrop(self.hwnd);
            for id in [TIMER_SLOW_ID, TIMER_FAST_ID, TIMER_AMBIENT_ID] {
                let _ = KillTimer(Some(self.hwnd), id);
            }
            for id in ALL_HOTKEYS {
                let _ = UnregisterHotKey(Some(self.hwnd), id);
            }
            if !self.win_event_hook.is_invalid() {
                let _ = UnhookWinEvent(self.win_event_hook);
            }
        }
    }

    fn mouse_dip(&self, lparam: LPARAM) -> (f32, f32) {
        let s = self.scale();
        (
            ((lparam.0 & 0xFFFF) as i16) as f32 / s,
            (((lparam.0 >> 16) & 0xFFFF) as i16) as f32 / s,
        )
    }

    fn slider_ratio(&self, kind: u8, id: u32, px: f32) -> Option<f32> {
        self.hits
            .sliders
            .iter()
            .find(|(_, k, i)| *k == kind && *i == id)
            .map(|(r, _, _)| ((px - r.x) / r.w.max(1.0)).clamp(0.0, 1.0))
    }
}

/// Every display, left to right (then top to bottom).
fn monitor_rects() -> Vec<RECT> {
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
    unsafe extern "system" fn add(_: HMONITOR, _: HDC, r: *mut RECT, out: LPARAM) -> windows::core::BOOL {
        (*(out.0 as *mut Vec<RECT>)).push(*r);
        true.into()
    }
    let mut v: Vec<RECT> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut v as *mut _ as isize));
    }
    v.sort_by_key(|r| (r.left, r.top));
    v
}

/// Where the island hangs from: the top of the screen, or the bottom of a taskbar docked there.
/// `work_top` is the top of the monitor's work area; `bar` is a taskbar that hides itself at the top
/// (it takes no room in the work area, so the island only moves while the bar is out).
fn hang_from(mon: RECT, work_top: i32, bar: Option<RECT>, over_fullscreen: bool) -> i32 {
    if over_fullscreen {
        return mon.top;
    }
    // A hidden taskbar leaves a line of a few pixels.
    let out = bar.map(|b| b.bottom).filter(|b| b - mon.top > 8 && *b < mon.top + (mon.bottom - mon.top) / 3);
    work_top.max(out.unwrap_or(mon.top)).clamp(mon.top, mon.bottom)
}

/// The taskbar (or another bar) that hides itself at the top of `mon`.
fn hidden_top_bar(mon: RECT) -> Option<HWND> {
    use windows::Win32::UI::Shell::{SHAppBarMessage, ABE_TOP, ABM_GETAUTOHIDEBAREX, APPBARDATA};
    let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, uEdge: ABE_TOP, rc: mon, ..Default::default() };
    let h = unsafe { SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut d) };
    (h != 0).then_some(HWND(h as *mut _))
}

/// Top of the part of `mon` that docked bars leave free.
fn work_top(mon: RECT) -> i32 {
    let middle = POINT { x: (mon.left + mon.right) / 2, y: (mon.top + mon.bottom) / 2 };
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let ok = unsafe { GetMonitorInfoW(MonitorFromPoint(middle, MONITOR_DEFAULTTOPRIMARY), &mut mi) }.as_bool();
    if ok { mi.rcWork.top } else { mon.top }
}

#[cfg(test)]
mod hang_tests {
    use super::*;

    const MON: RECT = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };

    fn bar(top: i32, bottom: i32) -> Option<RECT> {
        Some(RECT { left: 0, top, right: 1920, bottom })
    }

    #[test]
    fn a_taskbar_at_the_top_is_not_covered() {
        assert_eq!(hang_from(MON, 0, None, false), 0);
        assert_eq!(hang_from(MON, 48, None, false), 48);
        // A second monitor above the main one.
        let above = RECT { top: -1080, bottom: 0, ..MON };
        assert_eq!(hang_from(above, -1032, None, false), -1032);
    }

    #[test]
    fn a_taskbar_that_hides_itself_moves_the_island_only_while_it_is_out() {
        assert_eq!(hang_from(MON, 0, bar(-46, 2), false), 0);
        assert_eq!(hang_from(MON, 0, bar(-20, 28), false), 28);
        assert_eq!(hang_from(MON, 0, bar(0, 48), false), 48);
    }

    #[test]
    fn over_a_fullscreen_app_it_hangs_from_the_screen() {
        assert_eq!(hang_from(MON, 48, bar(0, 48), true), 0);
    }

    #[test]
    #[ignore = "reads this PC's taskbar"]
    fn taskbar_live() {
        for m in monitor_rects() {
            println!("{m:?}: work top {}, hidden bar {:?}", work_top(m), hidden_top_bar(m));
        }
    }
}

fn primary_monitor_rect() -> RECT {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return mi.rcMonitor;
        }
    }
    RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    }
}
