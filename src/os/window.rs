use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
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
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, ReleaseCapture, SetCapture, TrackMouseEvent, UnregisterHotKey,
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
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

use crate::config::{AppConfig, NotchStyle};
use crate::modules::audio::{looks_like_headphones, AppAudioSession, AudioController};
use crate::modules::brightness::{BrightnessState, BrightnessWorker};
use crate::modules::clipboard::{read_clipboard_text, ClipboardHistory};
use crate::modules::command::{self, CmdKind, Command};
use crate::modules::devices::{self, DeviceEvent, DeviceMonitor};
use crate::modules::discord::DiscordController;
use crate::modules::downloads::DownloadWatcher;
use crate::modules::lyrics::{
    active_line_index, fetch_lyrics_async, line_transition_near, LyricsResult,
};
use crate::modules::media::{MediaCmd, MediaSnapshot, MediaWorker};
use crate::modules::privacy::{sensors_in_use, SensorUse};
use crate::modules::screenshot::{
    clipboard_has_only_image, read_clipboard_image, screenshots_dir, ClipImage,
};
use crate::modules::search::open_google_search;
use crate::modules::shelf::FileShelf;
use crate::modules::shortcuts::ShortcutManager;
use crate::modules::spotify::SpotifyController;
use crate::modules::stopwatch::Stopwatch;
use crate::modules::system_events::{power_info, SysEvent, SystemEventMonitor};
use crate::modules::tasks::{TaskFilter, TaskManager};
use crate::modules::timer::{live_timer, TimerState};
use crate::modules::updater::{UpStatus, Updater};
use crate::modules::water::WaterTracker;
use crate::os::d2d::D2dRenderer;
use crate::state::{ExpandedTab, FocusMode, NotchState, NotchStateMachine, PeekKind};
use crate::ui::shell::{
    draw_settings_window, draw_shell, expanded_height_for, lyric_ticker_active, ShellData,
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

/// (Re)registers the three global shortcuts with the chosen modifier preset.
fn register_hotkeys(hwnd: HWND, preset: u8) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_SHIFT, MOD_WIN};
    let m = match preset {
        1 => MOD_CONTROL.0 | MOD_SHIFT.0,
        2 => MOD_WIN.0 | MOD_ALT.0,
        _ => MOD_CONTROL.0 | MOD_ALT.0,
    } | MOD_NOREPEAT.0;
    unsafe {
        for id in [HOTKEY_TOGGLE_HIDE, HOTKEY_SEARCH, HOTKEY_EXPAND, HOTKEY_PREV_TAB, HOTKEY_NEXT_TAB] {
            let _ = UnregisterHotKey(Some(hwnd), id);
        }
        let _ = RegisterHotKey(
            Some(hwnd),
            HOTKEY_TOGGLE_HIDE,
            HOT_KEY_MODIFIERS(m),
            b'D' as u32,
        );
        let _ = RegisterHotKey(
            Some(hwnd),
            HOTKEY_SEARCH,
            HOT_KEY_MODIFIERS(m),
            VK_SPACE.0 as u32,
        );
        let _ = RegisterHotKey(Some(hwnd), HOTKEY_EXPAND, HOT_KEY_MODIFIERS(m), b'N' as u32);
        // Keyboard navigation: the island never takes focus, so tab switching is a hotkey.
        let _ = RegisterHotKey(Some(hwnd), HOTKEY_PREV_TAB, HOT_KEY_MODIFIERS(m), 0x25); // VK_LEFT
        let _ = RegisterHotKey(Some(hwnd), HOTKEY_NEXT_TAB, HOT_KEY_MODIFIERS(m), 0x27); // VK_RIGHT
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

struct WindowInner {
    hwnd: HWND,
    cfg: AppConfig,
    sm: NotchStateMachine,
    d2d: D2dRenderer,
    hits: UiHitMap,
    dpi: f32,
    mon_rect: RECT,
    canvas_px: (i32, i32),
    last_region: (i32, i32, i32, i32),
    /// Left / right edge of the region below the flared ears.
    last_body: (i32, i32),
    aside: step_aside::Aside,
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
    missed: Vec<(PeekKind, String, String)>,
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
    agenda_announced: i64,
    drag: Option<(u8, u32)>,
    /// Button pressed on a shelf row (DIP position, index): moving far enough drags the file out.
    shelf_press: Option<(f32, f32, usize)>,
    /// Header tab being pressed: (tab, start x, dragging yet). Dragging reorders the tabs.
    tab_press: Option<(ExpandedTab, f32, bool)>,
    /// Standalone Settings window (see `settings_win`).
    settings_hwnd: Option<HWND>,
    settings_d2d: Option<D2dRenderer>,
    settings_hits: UiHitMap,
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

mod settings_win;
mod step_aside;

pub struct NotchWindow;

impl NotchWindow {
    pub fn run() -> windows::core::Result<()> {
        // Single instance: a second launch just exits.
        let _mutex =
            unsafe { CreateMutexW(None, true, w!("Local\\Notch.DynamicIsland.SingleInstance"))? };
        let second = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        // ISLET_MULTI=1 lets a development build run beside the installed one.
        if second && std::env::var_os("ISLET_MULTI").is_none() && another_instance_has_window() {
            return Ok(());
        }
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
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
        let mut sm = NotchStateMachine::new(&cfg);
        sm.set_tab_order(&cfg.tab_order);
        let hinst = unsafe { GetModuleHandleW(None)? };
        let tray_icon = make_notch_icon();
        let class_name = w!("NotchD2DWindowClass");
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
                w!("Islet"),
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

        let inner = Rc::new(RefCell::new(WindowInner {
            hwnd,
            cfg,
            sm,
            d2d,
            hits: UiHitMap::default(),
            dpi,
            mon_rect: RECT::default(),
            canvas_px: (1, 1),
            last_region: (0, 0, 0, 0),
            last_body: (0, 0),
            aside: Default::default(),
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
            missed: Vec::new(),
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
            agenda_announced: 0,
            drag: None,
            shelf_press: None,
            tab_press: None,
            settings_hwnd: None,
            settings_d2d: None,
            settings_hits: UiHitMap::default(),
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
            last_usb: None,
            last_media_accent: None,
            accent_from: DEFAULT_ACCENT,
            accent_to: DEFAULT_ACCENT,
            accent_t0: now,
            shortcuts: ShortcutManager::load(),
            shelf: FileShelf::load(),
            clipboard: ClipboardHistory::default(),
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
            task_input: String::new(),
            app_input: String::new(),
            task_filter: TaskFilter::Today,
        }));

        ACTIVE_WINDOW.with(|slot| *slot.borrow_mut() = Some(inner.clone()));

        unsafe {
            register_hotkeys(hwnd, inner.borrow().cfg.hotkey_mods);
            SetTimer(Some(hwnd), TIMER_SLOW_ID, 1000, None);
            SetTimer(Some(hwnd), TIMER_FAST_ID, 100, None);
        }
        devices::register_usb_notifications(hwnd);

        {
            let mut w = inner.borrow_mut();
            w.add_tray_icon();
            w.relayout();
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

/// True when a live Notch window exists. A leftover process that holds the
/// mutex but has no window (e.g. one stuck shutting down) does not count.
fn another_instance_has_window() -> bool {
    for _ in 0..20 {
        if unsafe { FindWindowW(w!("NotchD2DWindowClass"), PCWSTR::null()) }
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
                .join("islet-settings.json")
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

    /// Positions and sizes the window for the primary monitor and current DPI.
    fn relayout(&mut self) {
        self.mon_rect = primary_monitor_rect();
        let (cw, ch) = self.canvas_dip();
        let s = self.scale();
        let pw = (cw * s).ceil() as i32;
        let ph = (ch * s).ceil() as i32;
        self.canvas_px = (pw, ph);
        let mon_w = self.mon_rect.right - self.mon_rect.left;
        let shift = match self.cfg.h_position {
            1 => -(mon_w as f32 * 0.3) as i32,
            2 => (mon_w as f32 * 0.3) as i32,
            _ => 0,
        };
        let x = (self.mon_rect.left + (mon_w - pw) / 2 + shift).clamp(
            self.mon_rect.left,
            (self.mon_rect.right - pw).max(self.mon_rect.left),
        );
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                x,
                self.mon_rect.top,
                pw,
                ph,
                SWP_NOACTIVATE,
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
        let counting = live_timer(&self.timer, &self.quick).is_some() || self.stopwatch.running;
        let speakers_fading = self.last_slots > 0
            && self.cfg.speaker_mode == 1
            && crate::ui::shell::speaker_fading(&self.cfg, &self.discord.snapshot());
        let need = self.visible
            && (speakers_fading
                || self.accent_settling()
                || self.swapping()
                || (self.sm.state == NotchState::Expanded
                    && self.sm.active_tab == ExpandedTab::Tasks
                    && self.task_pop_state().is_some())
                || match self.sm.state {
                    NotchState::Collapsed => {
                        playing && !counting && self.cfg.style != NotchStyle::Minimal
                    }
                    NotchState::Peek => self
                        .sm
                        .peek
                        .as_ref()
                        .map(|p| p.kind == PeekKind::Media)
                        .unwrap_or(false),
                    NotchState::Expanded => match self.sm.active_tab {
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
                    NotchState::Hidden => false,
                });
        // 60 fps while the collapsed lyric ticker is up so line slides look smooth.
        let ms = if need
            && (self.swapping()
                || self.task_pop_state().is_some()
                || (self.sm.state == NotchState::Collapsed
                    && lyric_ticker_active(&self.lyrics_res, self.show_lyrics, playing)
                    && line_transition_near(
                        &self.lyrics_res.synced,
                        self.media_snap.live_position_secs(),
                    )))
        {
            16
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

    /// (line being sung, line due within `LOOKAHEAD`): the island grows for the next line before
    /// it appears, so a long line is never shown cropped while the width catches up.
    fn lyric_key(&self) -> (Option<usize>, Option<usize>) {
        let (lines, pos) = (
            &self.lyrics_res.synced,
            self.media_snap.live_position_secs(),
        );
        (
            active_line_index(lines, pos),
            active_line_index(lines, pos + LOOKAHEAD),
        )
    }

    /// Re-sizes the island when the sung lyric line changed since the last look.
    fn refresh_ticker_width(&mut self) {
        if self.show_lyrics
            && self.media_snap.is_playing
            && !self.lyrics_res.synced.is_empty()
            && self.lyric_key() != self.ticker_idx
        {
            self.update_live_width();
        }
    }

    /// The current media comes from Spotify and the Web API link is up.
    fn spotify_source(&self) -> bool {
        self.spotify.is_connected()
            && self
                .media_snap
                .source_app_id
                .to_ascii_lowercase()
                .contains("spotify")
    }

    /// Lyrics or the playlist drawer is open under the Music tab's player.
    fn lists_open(&self) -> bool {
        self.show_lists && self.spotify_source()
    }

    fn drawer_open(&self) -> bool {
        self.show_lyrics || (self.show_lists && self.spotify_source())
    }

    /// ...and Spotify reports an active device, so its own slider can be driven.
    fn spotify_active(&self) -> bool {
        self.spotify_source() && self.spotify.snapshot().volume.is_some()
    }

    fn update_live_width(&mut self) {
        // The minimal bar shows no text, so nothing may widen it: the lyric glide used to write
        // straight to the width and stretch the bar along with every line.
        if self.cfg.style == NotchStyle::Minimal {
            self.ticker_idx = self.lyric_key();
            self.glide = None;
            self.sm.width_glide = false;
            let cfg = self.cfg.clone();
            self.sm.set_live_width(None, &cfg);
            self.sm.set_live_tall(false, &cfg);
            return;
        }
        let old_idx = self.ticker_idx;
        let mut tall = false;
        let w = if live_timer(&self.timer, &self.quick).is_some() || self.stopwatch.running {
            Some(250.0)
        } else if self.media_snap.is_playing && self.media_snap.has_track() {
            // The island hugs whatever it shows: the sung lyric line, else the title, and
            // springs to the new width whenever that text changes.
            let text = if lyric_ticker_active(&self.lyrics_res, self.show_lyrics, true) {
                let lines = &self.lyrics_res.synced;
                self.ticker_idx = self.lyric_key();
                let text_of = |i: Option<usize>| match i.map(|i| lines[i].text.trim()) {
                    Some(t) if !t.is_empty() => t.to_string(),
                    _ => self.media_snap.title.clone(),
                };
                let (now, ahead) = self.ticker_idx;
                // Size for whichever of the current / upcoming line is wider.
                let (a, b) = (text_of(now), text_of(ahead));
                let m = |t: &str| self.d2d.measure_text(t, self.d2d.lyric_font());
                if m(&b) > m(&a) {
                    b
                } else {
                    a
                }
            } else {
                self.ticker_idx = (None, None);
                self.media_snap.title.clone()
            };
            // Keep the mic badge / speaker avatars inside the window: the island may not
            // grow so wide that their ears fall outside the canvas.
            let left: f32 = if self.last_badge { 44.0 } else { 12.0 };
            let right = if self.last_slots > 0 {
                18.0 + self.last_slots as f32 * crate::ui::shell::SPEAKER_SLOT
            } else {
                12.0
            };
            let max_w = (self.cfg.expanded_width + 36.0)
                .min(self.canvas_dip().0 - 2.0 * left.max(right))
                .max(252.0);
            crate::state::MAX_ISLAND_W
                .store(max_w.to_bits(), std::sync::atomic::Ordering::Relaxed);
            let max_text = max_w - 2.0 * 46.0 - 10.0;
            let (l1, l2) =
                crate::ui::shell::wrap_lyric(&self.d2d, &text, self.d2d.lyric_font(), max_text);
            tall = l2.is_some();
            let tw = self
                .d2d
                .measure_text(&l1, self.d2d.lyric_font())
                .max(l2.map_or(0.0, |s| self.d2d.measure_text(&s, self.d2d.lyric_font())));
            Some((tw + 2.0 * 46.0 + 10.0).clamp(252.0, max_w))
        } else {
            None
        };
        // Room for the privacy dots.
        let dots = self.sensors.mic as u8 + self.sensors.camera as u8;
        let w = if dots > 0 {
            Some(w.unwrap_or(self.cfg.collapsed_width) + 6.0 + 9.0 * dots as f32)
        } else {
            w
        };
        // Decide whether this width change should glide in sync with the text change.
        let to = w
            .map(|v| v.max(self.cfg.collapsed_width))
            .unwrap_or(self.cfg.collapsed_width);
        let line_changed = self.ticker_idx != old_idx && self.ticker_idx.1.is_some();
        let from = self.sm.width.value;
        let cfg = self.cfg.clone();
        self.sm.set_live_width(w, &cfg);
        self.sm.set_live_tall(tall, &cfg);
        if self.sm.state == NotchState::Collapsed
            && (to - from).abs() > 1.5
            && (to - self.sm.live_width.unwrap_or(0.0)).abs() < 0.5
        {
            let kind = if line_changed {
                let (now, ahead) = self.ticker_idx;
                let lines = &self.lyrics_res.synced;
                match (now, ahead) {
                    // Growing for the next line: start early so it is fully open when it lands.
                    (n, Some(a)) if n != Some(a) => Some(GlideKind::Line {
                        time: lines[a].time_secs - LOOKAHEAD,
                    }),
                    (Some(n), _) => Some(GlideKind::Line {
                        time: lines[n].time_secs,
                    }),
                    _ => None,
                }
            } else if self.swap_progress() < 1.0 {
                Some(GlideKind::Timed {
                    t0: self.swap_t0,
                    dur: SWAP_SECS,
                })
            } else {
                None
            };
            if let Some(kind) = kind {
                self.glide = Some(Glide { from, to, kind });
                self.sm.width_glide = true;
            }
        }
    }

    /// Advances an active width glide; called at the start of every paint.
    fn apply_glide(&mut self) {
        let Some(g) = &self.glide else { return };
        let (p, ends) = match g.kind {
            GlideKind::Line { time } => (
                ((self.media_snap.live_position_secs() + crate::modules::lyrics::lyric_lead()
                    - time)
                    / 0.38) as f32,
                !self.media_snap.is_playing,
            ),
            GlideKind::Timed { t0, dur } => (t0.elapsed().as_secs_f32() / dur, false),
        };
        let p = p.clamp(0.0, 1.0);
        let e = if ends || self.sm.state != NotchState::Collapsed {
            1.0
        } else {
            1.0 - (1.0 - p).powi(3)
        };
        if e >= 1.0 {
            self.sm.width.velocity = 0.0;
            if self.sm.state == NotchState::Collapsed {
                self.sm.width.value = g.to + (self.sm.width.target - g.to);
            }
            self.glide = None;
            self.sm.width_glide = false;
        } else {
            self.sm.width.value = g.from + (g.to - g.from) * e;
            self.sm.width.velocity = 0.0;
        }
    }

    /// Clips the window to the island so everything outside it is click-through.
    fn update_region(&mut self, badge: bool) {
        let (cw, _) = self.canvas_dip();
        let s = self.scale();
        let w = self.sm.width.value.max(self.sm.width.target);
        let h = self.sm.height.value.max(self.sm.height.target);
        // The minimal bar draws neither badge nor avatars: don't reserve (click-blocking) room.
        let minimal =
            self.cfg.style == NotchStyle::Minimal && self.sm.state == NotchState::Collapsed;
        let ear = if minimal { 6.0 } else { 12.0 };
        // Room for the mute / deafen badge on the left.
        let badge = badge && !minimal;
        let slots = if minimal { 0 } else { self.last_slots };
        let left_ear = if badge { 44.0 } else { ear };
        let px_l = |v: f32| (v * s).floor() as i32;
        let px_r = |v: f32| (v * s).ceil() as i32;
        let (left, right) = ((cw - w) * 0.5, (cw + w) * 0.5);
        // Room for the speaker avatars on the right.
        let right_ear = if slots > 0 {
            ear + 6.0 + slots as f32 * crate::ui::shell::SPEAKER_SLOT
        } else {
            ear
        };
        let mut r = (
            px_l(left - left_ear).max(0),
            0,
            px_r(right + right_ear).min(self.canvas_px.0),
            px_r(self.sm.top_offset.value + h + 2.0).min(self.canvas_px.1),
        );
        // At rest the flared ears only exist in the top few pixels; below them the region hugs
        // the body so clicks beside the island reach whatever is there.
        let mut body = (
            if badge { r.0 } else { px_l(left - 1.0).max(0) },
            if slots > 0 { r.2 } else { px_r(right + 1.0).min(self.canvas_px.0) },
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
            || matches!(self.sm.state, NotchState::Expanded | NotchState::Hidden)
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

    fn paint(&mut self) {
        if self.sm.state == NotchState::Hidden {
            self.set_visible(false);
            return;
        }
        self.apply_glide();
        // One snapshot for both the clip region and the draw, so the badge is never clipped.
        let dc_state = self.discord.snapshot();
        self.last_badge = crate::ui::shell::voice_badge_visible(&self.cfg, &dc_state);
        self.last_slots = crate::ui::shell::speaker_slots(&self.cfg, &dc_state);
        self.update_region(self.last_badge);
        let art = self.art_bitmap();
        let shot = self.shot_bitmap();
        let (swap, art_swap) = (self.swap_progress(), self.art_swap_progress());
        if art_swap >= 1.0 {
            self.prev_art = None;
        }
        let (cw, _) = self.canvas_dip();
        let sp_state = self.spotify.snapshot();
        let up_state = self.updater.snapshot();
        // Only the Tasks tab lists tasks; skip the allocate+sort on every other frame.
        let tasks_tab =
            self.sm.state == NotchState::Expanded && self.sm.active_tab == ExpandedTab::Tasks;
        let filtered = if tasks_tab {
            self.tasks.filtered(self.task_filter)
        } else {
            Vec::new()
        };
        let open = self.tasks.open_count();
        // Home search doubles as a command bar (maths, units, currency, timers, "open …").
        let cmd: Option<Command> = if self.sm.state == NotchState::Expanded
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
        let (ar, ag, ab) = self.accent_rgb();
        let data = ShellData {
            anim_t: self.started.elapsed().as_secs_f32(),
            media: &self.media_snap,
            art: art.as_ref(),
            shot: shot.as_ref(),
            lyrics: &self.lyrics_res,
            show_lyrics: self.show_lyrics,
            show_lists: self.show_lists,
            sp_ctl: self.spotify_source(),
            src_vol: self.src_vol,
            settings_page: self.settings_page,
            prev_art: if art_swap < 1.0 {
                self.prev_art.as_ref()
            } else {
                None
            },
            art_swap,
            prev_title: &self.prev_title,
            prev_artist: &self.prev_artist,
            swap,
            seek_preview: self.seek_preview,
            master_vol: self.master_vol,
            master_muted: self.master_muted,
            brightness: self.bright_state,
            app_sessions: &self.app_sessions,
            discord: &dc_state,
            spotify: &sp_state,
            update: &up_state,
            search_text: &self.search_text,
            task_input: &self.task_input,
            app_input: &self.app_input,
            focused_input: self.focused_input,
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
            task_pop: self.task_pop_state(),
        };
        self.d2d.begin_draw();
        draw_shell(&self.d2d, &self.sm, &self.cfg, &data, cw, &mut self.hits);
        let result = self.d2d.end_draw();
        drop(filtered);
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
        self.paint();
        // Switches between 30 and 60 fps around lyric line changes.
        self.update_ambient();
        let input_waiting = unsafe { (GetQueueStatus(QS_INPUT) >> 16) != 0 };
        if self.ambient_active && self.ambient_ms <= 16 && !input_waiting {
            self.ambient_chain = true;
            self.ambient_posted = Instant::now();
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_ANIM_TICK, WPARAM(3), LPARAM(0));
            }
        }
    }

    fn tick(&mut self) {
        let want_h = expanded_height_for(
            &self.cfg,
            self.sm.active_tab,
            self.media_snap.has_session,
            self.drawer_open(),
            self.lists_open(),
        );
        if (self.sm.expanded_h - want_h).abs() > 0.01 {
            let cfg = self.cfg.clone();
            self.sm.set_expanded_height(want_h, &cfg);
        }
        let out = self.sm.tick(&self.cfg);
        self.set_anim_timer(out.needs_timer && self.visible);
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
                let _ = SetForegroundWindow(self.hwnd);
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

    /// Shows a reminder now, or keeps it for when the island is visible again.
    fn important_peek(&mut self, kind: PeekKind, title: String, subtitle: String) {
        // While hidden (fullscreen game) or expanded a peek can't show, so keep it
        // for when the island is back to its resting state.
        if matches!(self.sm.state, NotchState::Hidden | NotchState::Expanded) {
            self.missed.retain(|(k, _, _)| *k != kind);
            self.missed.push((kind, title, subtitle));
        } else {
            let cfg = self.cfg.clone();
            self.sm.show_peek(kind, title, subtitle, &cfg);
        }
    }

    /// Shows the latest reminder that fired while the island was hidden.
    fn replay_missed(&mut self) {
        if self.sm.state == NotchState::Hidden {
            return;
        }
        if let Some((kind, title, sub)) = self.missed.pop() {
            let sub = if self.missed.is_empty() {
                sub
            } else {
                format!("{sub} · +{} more", self.missed.len())
            };
            self.missed.clear();
            let cfg = self.cfg.clone();
            self.sm.show_peek(kind, title, sub, &cfg);
            self.tick();
        }
    }

    fn check_fullscreen(&mut self) {
        let fs = self.cfg.hide_in_fullscreen && self.foreground_is_fullscreen();
        let cfg = self.cfg.clone();
        let was = self.sm.state;
        self.sm.set_fullscreen_hidden(fs, &cfg);
        if self.sm.state == NotchState::Hidden {
            if self.focused_input.is_some() {
                self.set_smart_focus(None);
            }
            self.set_visible(false);
        } else if was == NotchState::Hidden {
            self.replay_missed();
            self.paint();
        }
    }

    fn toggle_privacy(&mut self) {
        self.cfg.exclude_from_capture = !self.cfg.exclude_from_capture;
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
        self.cfg.save();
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

    fn select_tab(&mut self, tab: ExpandedTab) {
        // Tabs switched off in Settings stay unreachable (Home rings, reminders, wheel).
        if let Some(i) = ExpandedTab::ALL.iter().position(|t| *t == tab) {
            if i > 0 && self.cfg.hidden_tabs & (1 << i) != 0 {
                return;
            }
        }
        if self.sm.active_tab != tab {
            self.scroll = 0;
            self.scroll2 = 0;
        }
        let cfg = self.cfg.clone();
        self.sm.expanded_h = expanded_height_for(
            &cfg,
            tab,
            self.media_snap.has_session,
            self.drawer_open(),
            self.lists_open(),
        );
        self.sm.expand(tab, &cfg);
        if tab == ExpandedTab::HUD {
            self.app_sessions = self.audio.list_app_sessions();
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

    /// Enter on a command-bar result. Shows its confirmation as a peek once the island collapses.
    fn run_command(&mut self, cmd: Command) {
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
                (PeekKind::Timer, "Timer started", sub)
            }
            CmdKind::Stopwatch => {
                self.stopwatch.start();
                self.focus_mode = FocusMode::Stopwatch;
                (
                    PeekKind::Timer,
                    "Stopwatch running",
                    "Open the Focus tab to lap".to_string(),
                )
            }
            CmdKind::Power(a) => {
                if a.run() {
                    (PeekKind::Notice, a.label(), String::new())
                } else {
                    (PeekKind::Notice, "Couldn't run", a.label().to_string())
                }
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

    fn handle_action(&mut self, act: UiAction) {
        let cfg = self.cfg.clone();
        match act {
            UiAction::ToggleExpand => {
                self.sm.toggle_expand(&cfg);
                if self.sm.state == NotchState::Expanded && self.sm.active_tab == ExpandedTab::HUD {
                    self.app_sessions = self.audio.list_app_sessions();
                }
            }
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
            UiAction::ToggleMascot => {
                self.cfg.mascot_enabled = !self.cfg.mascot_enabled;
                self.cfg.save();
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
                self.sm.peek = None;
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
                    &self.cfg.summary(),
                    &crash,
                );
                let url = format!(
                    "https://github.com/Upr1s1ng/islet/issues/new?title={}&body={}",
                    crate::modules::lyrics::url_encode("Bug: "),
                    crate::modules::lyrics::url_encode(&format!(
                        "**What happened?**\n\n\n---\n{body}"
                    ))
                );
                crate::modules::command::launch(&url);
            }
            UiAction::ResetSettings => {
                self.cfg = AppConfig::default();
                self.cfg.apply_globals();
                self.cfg.save();
                let cfg = self.cfg.clone();
                self.sm.apply_targets(&cfg);
                let t = self.last_media_accent;
                self.sync_accent(t);
            }
            UiAction::ExportSettings => {
                self.cfg.save();
                let from = crate::config::app_data_dir().join("config.json");
                let ok =
                    Self::settings_share_path().is_some_and(|to| std::fs::copy(from, to).is_ok());
                let (t, s) = if ok {
                    ("Settings exported", "islet-settings.json on your Desktop")
                } else {
                    ("Export failed", "Couldn't write to the Desktop")
                };
                self.sm.show_peek(PeekKind::Notice, t, s.to_string(), &cfg);
            }
            UiAction::ImportSettings => match Self::settings_share_path().filter(|p| p.exists()) {
                Some(p) => {
                    self.cfg = AppConfig::load_from(&p);
                    self.cfg.apply_globals();
                    self.cfg.save();
                    let cfg = self.cfg.clone();
                    self.sm.apply_targets(&cfg);
                    let t = self.last_media_accent;
                    self.sync_accent(t);
                    self.sm.show_peek(
                        PeekKind::Notice,
                        "Settings imported",
                        "from islet-settings.json".to_string(),
                        &cfg,
                    );
                }
                None => self.sm.show_peek(
                    PeekKind::Notice,
                    "Nothing to import",
                    "Put islet-settings.json on your Desktop".to_string(),
                    &cfg,
                ),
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
                    &self.cfg.summary(),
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
                let on = !self.spotify.snapshot().shuffle;
                self.spotify.set_shuffle(on);
            }
            UiAction::SpRepeat => self.spotify.cycle_repeat(),
            UiAction::SpLike => self.spotify.toggle_like(),
            UiAction::SpLists => {
                self.show_lists = !self.show_lists;
                if self.show_lists {
                    self.scroll = 0;
                    self.spotify.refresh_playlists();
                }
                let tab = self.sm.active_tab;
                self.sm.expanded_h = expanded_height_for(
                    &self.cfg,
                    tab,
                    self.media_snap.has_session,
                    self.drawer_open(),
                    self.lists_open(),
                );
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
            UiAction::SpView(q) => self.spotify.set_view_queue(q),
            UiAction::SpAdd(i) => {
                let rows = crate::modules::spotify::playlist_rows(&self.spotify.snapshot());
                if let Some((p, _)) = rows.get(i) {
                    if self.spotify.add_current_to(&p.id) {
                        let cfg = self.cfg.clone();
                        self.sm.show_peek(PeekKind::Notice, "Added to playlist", p.name.clone(), &cfg);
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
            UiAction::ClearShelf => self.shelf.clear(),
            UiAction::CopyClip(idx) => {
                if let Some(c) = self.clipboard.entries.get(idx).cloned() {
                    self.clipboard.copy_to_clipboard(self.hwnd, &c.text);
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
            UiAction::ToggleFastAnimation => {
                self.cfg.fast_animation = !self.cfg.fast_animation;
                self.cfg.save();
            }
            UiAction::SetHotkeyMods(i) => {
                self.cfg.hotkey_mods = i.min(2);
                self.cfg.save();
                register_hotkeys(self.hwnd, self.cfg.hotkey_mods);
            }
            UiAction::SetQuietWindow(i) => {
                self.cfg.quiet_window = i.min(2);
                self.cfg.save();
            }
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
                self.cfg.accent_theme = i.min(5);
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

    /// Layout / charger / battery events. Runs on the 1 s tick and straight away when Windows
    /// broadcasts a power-status change, so unplugging shows its alert without the poll delay.
    fn poll_system_events(&mut self) {
        let cfg = self.cfg.clone();
        if let Some(ev) = self.sys_events.poll_slow() {
            match ev {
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
                SysEvent::CapsLock(_) => {}
            }
        }
    }

    fn on_slow_timer(&mut self) {
        self.slow_ticks += 1;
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
            if self.cfg.theme == 2 {
                self.cfg.apply_globals();
            }
        }
        if self.sm.state == NotchState::Expanded && self.sm.active_tab == ExpandedTab::HUD {
            self.stats.sample();
            self.paint();
        }
        self.poll_volume();
        let cfg = self.cfg.clone();
        self.check_fullscreen();
        if self.slow_ticks.is_multiple_of(5) {
            let quiet = unsafe { SHQueryUserNotificationState() }
                .is_ok_and(|s| s == windows::Win32::UI::Shell::QUNS_QUIET_TIME);
            crate::state::FOCUS_ASSIST.store(quiet, std::sync::atomic::Ordering::Relaxed);
        }
        if self.slow_ticks == 1 {
            crate::modules::weather::set_notify(self.hwnd.0 as isize, WM_RATES_READY);
        }
        if self.slow_ticks.is_multiple_of(10) {
            if let Some((t, sub)) = crate::modules::agenda::due_soon(&mut self.agenda_announced) {
                self.sm.show_peek(PeekKind::Notice, t, sub, &cfg);
            }
        }
        if self.slow_ticks == 3 {
            if let Some((t, sub)) = crate::modules::updater::whats_new_once() {
                let cfg = self.cfg.clone();
                self.sm.show_peek(PeekKind::Notice, t, sub, &cfg);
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
                            self.sm.show_peek(PeekKind::Notice, label, app, &cfg);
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
        if self.sm.state == NotchState::Collapsed && !self.missed.is_empty() {
            self.replay_missed();
        }
        self.water.roll_day();
        let mut chime = false;
        if self.water.should_remind() {
            let sub = format!(
                "{} of {} ml today",
                self.water.state.taken_ml, self.water.state.goal_ml
            );
            self.important_peek(PeekKind::Water, "Time to drink".into(), sub);
            self.water.snooze(45);
            chime = true;
        }
        if let Some(title) = self.tasks.pop_due_reminder() {
            self.important_peek(PeekKind::Task, "Reminder".into(), title);
            chime = true;
        }
        let was_break = self.timer.is_break;
        if self.timer.tick() {
            let (t, s) = if was_break {
                ("Break over", "Ready for the next focus round")
            } else {
                ("Focus session done", "Nice work — take a short break")
            };
            self.important_peek(PeekKind::Timer, t.into(), s.into());
            chime = true;
        }
        if self.quick.tick() {
            let sub = if self.quick.label == "Timer" {
                command::fmt_words(self.quick.total_secs)
            } else {
                self.quick.label.clone()
            };
            self.important_peek(PeekKind::Timer, "Timer done".into(), sub);
            chime = true;
        }
        if chime && cfg.chimes_enabled && self.sm.state != NotchState::Hidden {
            play_chime();
        }
        self.poll_system_events();
        // Idle: hand cold pages back to the OS so the working set stays small.
        // Pages fault back in on demand, so this is invisible to the user.
        if self.slow_ticks.is_multiple_of(20)
            && matches!(self.sm.state, NotchState::Collapsed | NotchState::Hidden)
        {
            unsafe {
                let _ = windows::Win32::System::Threading::SetProcessWorkingSetSize(
                    GetCurrentProcess(),
                    usize::MAX,
                    usize::MAX,
                );
            }
        }
        if self.sm.state == NotchState::Expanded
            && self.sm.active_tab == ExpandedTab::HUD
            && self.slow_ticks.is_multiple_of(2)
        {
            self.app_sessions = self.audio.list_app_sessions();
        }
        let has_live = self.media_snap.is_playing
            || live_timer(&self.timer, &self.quick).is_some()
            || self.stopwatch.running;
        self.sm.update_mascot_idle(&cfg, has_live);
        self.drain_lyrics();
        self.update_live_width();
        self.tick();
        if self.visible {
            self.paint();
        }
    }

    /// Reads the master volume and shows the HUD when it moved. Event driven (`WM_VOLUME`); the
    /// 1 s timer calls it too in case an event was lost.
    fn poll_volume(&mut self) {
        let (v, m) = self.audio.get_master_volume();
        let changed = (v - self.master_vol).abs() > 0.004 || m != self.master_muted;
        if changed {
            self.master_vol = v;
            self.master_muted = m;
            if self.cfg.hud_enabled
                && Instant::now() >= self.vol_suppress_until
                && self.sm.state != NotchState::Expanded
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

    fn on_fast_timer(&mut self) {
        // Keep the Music tab's app-volume slider in step with Spotify's own volume.
        let mut src_changed = false;
        if self.sm.state == NotchState::Expanded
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

    /// Peeks pushed by other programs through the `\\.\pipe\islet` pipe.
    fn on_live(&mut self) {
        use crate::modules::live::LiveMsg;
        let msgs = self.live.drain();
        if msgs.is_empty() {
            return;
        }
        let cfg = self.cfg.clone();
        for m in msgs.into_iter().rev().take(1) {
            match m {
                LiveMsg::Notify { title, sub } => {
                    self.sm.show_peek(PeekKind::Notice, title, sub, &cfg)
                }
                LiveMsg::Timer { secs, label } => {
                    self.quick
                        .start_quick(secs, if label.is_empty() { "Timer" } else { &label });
                    self.focus_mode = FocusMode::Timer;
                    self.update_live_width();
                }
                LiveMsg::Progress { pct, label } => {
                    let sub = if label.is_empty() {
                        format!("{pct}%")
                    } else {
                        format!("{pct}% · {label}")
                    };
                    self.sm.show_peek(
                        PeekKind::Download,
                        if pct >= 100 { "Done" } else { "In progress" },
                        sub,
                        &cfg,
                    );
                }
            }
        }
        self.tick();
        if self.visible {
            self.paint();
        }
    }

    fn on_downloads(&mut self) {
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
    fn on_update_state(&mut self) {
        let w = self;
        if let UpStatus::Available(v) = w.updater.snapshot().status {
            if w.update_announced != v {
                w.update_announced = v.clone();
                let cfg = w.cfg.clone();
                w.sm.show_peek(
                    PeekKind::Download,
                    "Update available",
                    format!("Islet v{v} · open Settings to install"),
                    &cfg,
                );
            }
        }
        if w.visible {
            w.paint();
        }
    }

    fn on_devices(&mut self) {
        let events = self.devices.drain();
        // Drain even when alerts are off so the queue never grows.
        if !self.cfg.device_alerts {
            return;
        }
        for ev in events {
            self.show_device_peek(&ev);
        }
    }

    /// A USB arrival/removal from `WM_DEVICECHANGE`. Composite devices announce several
    /// interfaces, so the same event repeated within a couple of seconds is shown once.
    fn on_usb_event(&mut self, ev: DeviceEvent) {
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

    fn show_device_peek(&mut self, ev: &DeviceEvent) {
        let kind = match ev {
            DeviceEvent::Usb { connected, .. } => PeekKind::Usb(*connected),
            DeviceEvent::Bluetooth { connected, .. } => PeekKind::Bluetooth(*connected),
            DeviceEvent::Network { kind, up, .. } => PeekKind::Network {
                kind: *kind,
                up: *up,
            },
        };
        let (title, subtitle) = ev.text();
        let cfg = self.cfg.clone();
        self.sm.show_peek(kind, title, subtitle, &cfg);
        self.tick();
        if self.visible {
            self.paint();
        }
    }

    fn on_brightness_update(&mut self) {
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
            && self.sm.state != NotchState::Expanded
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

    fn on_char(&mut self, code: u16) {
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
        self.paint();
    }

    fn add_tray_icon(&mut self) {
        unsafe {
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: WM_TRAY,
                hIcon: self.tray_icon,
                ..Default::default()
            };
            let tip: Vec<u16> = "Islet".encode_utf16().collect();
            nid.szTip[..tip.len()].copy_from_slice(&tip);
            self.tray_added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        }
    }

    fn remove_tray_icon(&mut self) {
        if !self.tray_added {
            return;
        }
        unsafe {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: 1,
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            self.tray_added = false;
        }
    }

    fn show_tray_menu(&self) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };
            let _ = AppendMenuW(menu, MF_STRING, IDM_TOGGLE, w!("Open / close\tCtrl+Alt+N"));
            let _ = AppendMenuW(menu, MF_STRING, IDM_SETTINGS, w!("Settings"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(
                menu,
                MF_STRING | check(self.sm.manual_hidden),
                IDM_HIDE,
                w!("Hide Islet\tCtrl+Alt+D"),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING | check(self.autostart),
                IDM_AUTOSTART,
                w!("Start with Windows"),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING | check(self.cfg.exclude_from_capture),
                IDM_PRIVACY,
                w!("Hide from screen capture"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, IDM_EXIT, w!("Quit Islet"));
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            // TPM_RETURNCMD: the window state is borrowed right now, so re-post the
            // choice instead of letting the menu send WM_COMMAND into a busy wndproc.
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                pt.x,
                pt.y,
                Some(0),
                self.hwnd,
                None,
            );
            let _ = PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            if cmd.0 != 0 {
                let _ = PostMessageW(
                    Some(self.hwnd),
                    WM_COMMAND,
                    WPARAM(cmd.0 as usize),
                    LPARAM(0),
                );
            }
        }
    }

    fn cleanup(&mut self) {
        self.set_anim_timer(false);
        self.discord.stop();
        self.spotify.stop();
        self.remove_tray_icon();
        unsafe {
            let _ = RemoveClipboardFormatListener(self.hwnd);
            let _ = RevokeDragDrop(self.hwnd);
            for id in [TIMER_SLOW_ID, TIMER_FAST_ID, TIMER_AMBIENT_ID] {
                let _ = KillTimer(Some(self.hwnd), id);
            }
            for id in [HOTKEY_TOGGLE_HIDE, HOTKEY_SEARCH, HOTKEY_EXPAND, HOTKEY_PREV_TAB, HOTKEY_NEXT_TAB] {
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

/// Builds the tray/window icon at runtime: a white pill with two "eyes".
fn make_notch_icon() -> HICON {
    // The app icon linked into the exe (assets/icon.res); the drawn pill below is the fallback.
    unsafe {
        if let Ok(h) = windows::Win32::System::LibraryLoader::GetModuleHandleW(None) {
            if let Ok(icon) = windows::Win32::UI::WindowsAndMessaging::LoadIconW(
                Some(h.into()),
                windows::core::PCWSTR(std::ptr::dangling::<u16>()),
            ) {
                return icon;
            }
        }
    }
    const S: i32 = 32;
    let mut px = vec![0u32; (S * S) as usize];
    let (cx, cy, hw, hh) = (16.0f32, 16.0f32, 14.0f32, 7.5f32);
    for y in 0..S {
        for x in 0..S {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            // Signed distance to a capsule
            let qx = ((fx - cx).abs() - (hw - hh)).max(0.0);
            let qy = (fy - cy).abs();
            let d = (qx * qx + qy * qy).sqrt() - hh;
            let mut a = (0.5 - d).clamp(0.0, 1.0);
            // Eyes (cut out)
            for ex in [11.5f32, 20.5] {
                let de = ((fx - ex).powi(2) / 4.0 + (fy - cy).powi(2) / 9.0).sqrt() - 1.0;
                a *= (de * 2.0 + 0.5).clamp(0.0, 1.0);
            }
            let v = (a * 255.0) as u32;
            px[(y * S + x) as usize] = (v << 24) | (v << 16) | (v << 8) | v;
        }
    }
    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: S,
                biHeight: -S,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(color) = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            return HICON::default();
        };
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u32, px.len());
        let mask_bits = vec![0u8; (S * S / 8) as usize];
        let mask = CreateBitmap(S, S, 1, 1, Some(mask_bits.as_ptr() as *const _));
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(HGDIOBJ(color.0));
        let _ = DeleteObject(HGDIOBJ(mask.0));
        icon
    }
}

fn play_chime() {
    unsafe {
        let _ = windows::Win32::Media::Audio::PlaySoundW(
            w!("Notification.Default"),
            None,
            windows::Win32::Media::Audio::SND_ALIAS | windows::Win32::Media::Audio::SND_ASYNC,
        );
    }
}

fn is_autostart_enabled() -> bool {
    unsafe {
        let mut key = Default::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            Some(0),
            KEY_READ,
            &mut key,
        )
        .is_err()
        {
            return false;
        }
        let ok = RegQueryValueExW(key, w!("Islet"), None, None, None, None).is_ok()
            || RegQueryValueExW(key, w!("Notch"), None, None, None, None).is_ok();
        let _ = RegCloseKey(key);
        ok
    }
}

fn toggle_autostart() {
    let enabled = is_autostart_enabled();
    unsafe {
        let mut key = Default::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            Some(0),
            KEY_READ | KEY_WRITE,
            &mut key,
        )
        .is_err()
        {
            return;
        }
        if enabled {
            let _ = RegDeleteValueW(key, w!("Notch"));
            let _ = RegDeleteValueW(key, w!("Islet"));
        } else if let Ok(exe) = std::env::current_exe() {
            let val = format!("\"{}\"", exe.display());
            let wide: Vec<u16> = val.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            let _ = RegSetValueExW(key, w!("Islet"), Some(0), REG_SZ, Some(bytes));
            let _ = RegDeleteValueW(key, w!("Notch"));
        }
        let _ = RegCloseKey(key);
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_obj: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    ACTIVE_WINDOW.with(|slot| {
        if let Some(rc) = slot.borrow().as_ref() {
            if let Ok(mut w) = rc.try_borrow_mut() {
                w.check_fullscreen();
            }
        }
    });
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let rc_opt = ACTIVE_WINDOW.with(|slot| slot.borrow().clone());
    let Some(rc) = rc_opt else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };
    let Ok(mut w) = rc.try_borrow_mut() else {
        // Worker notifications are one-shot: remember them and retry once the borrow is free.
        let missed = match msg {
            WM_MEDIA_UPDATE => Some(&MISSED_MEDIA),
            WM_DOWNLOAD_DONE => Some(&MISSED_DOWNLOADS),
            WM_DEVICES_UPDATE => Some(&MISSED_DEVICES),
            WM_BRIGHT_UPDATE => Some(&MISSED_BRIGHT),
            WM_RATES_READY => Some(&MISSED_RATES),
            WM_UPDATE_STATE => Some(&MISSED_UPDATE),
            WM_LIVE_UPDATE => Some(&MISSED_LIVE),
            WM_DEVICECHANGE => {
                if let Some(ev) = devices::usb_event(wparam.0, lparam.0) {
                    MISSED_USB.with(|q| q.borrow_mut().push(ev));
                    SetTimer(Some(hwnd), TIMER_REPLAY_ID, 150, None);
                }
                return LRESULT(1);
            }
            _ => None,
        };
        if let Some(flag) = missed {
            flag.store(true, Ordering::Relaxed);
            SetTimer(Some(hwnd), TIMER_REPLAY_ID, 150, None);
            return LRESULT(0);
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };

    if msg == TASKBAR_CREATED.load(Ordering::Relaxed) && msg != 0 {
        // Explorer restarted: the tray icon is gone, add it back.
        w.add_tray_icon();
        return LRESULT(0);
    }

    match msg {
        WM_ANIM_TICK => {
            w.aside_pump();
            if wparam.0 == 1 {
                w.paint();
            } else if wparam.0 == 3 {
                w.ambient_frame();
            } else if wparam.0 == 2 {
                w.frame_pending = false;
                if w.anim_active {
                    w.tick();
                }
            } else if w.anim_active {
                w.tick();
            }
            LRESULT(0)
        }
        WM_MEDIA_UPDATE => {
            w.handle_media_update();
            LRESULT(0)
        }
        WM_DRAG_ENTER => {
            if w.sm.state != NotchState::Hidden {
                w.drag_active = true;
                w.select_tab(ExpandedTab::Shelf);
                let cfg = w.cfg.clone();
                w.sm.on_hover_change(true, &cfg);
                w.tick();
                w.paint();
            }
            LRESULT(0)
        }
        WM_DRAG_LEAVE | WM_DRAG_DROP => {
            w.drag_active = false;
            let paths = crate::os::drop::DROPPED.with(|d| std::mem::take(&mut *d.borrow_mut()));
            if !paths.is_empty() {
                w.shelf.add_paths(&paths);
                w.select_tab(ExpandedTab::Shelf);
            }
            let cfg = w.cfg.clone();
            w.sm.on_hover_change(false, &cfg);
            if msg == WM_DRAG_DROP {
                // Let the user see what landed before tucking away.
                w.sm.arm_auto_collapse(Duration::from_millis(2500));
            }
            w.tick();
            w.paint();
            LRESULT(0)
        }
        WM_VOLUME => {
            w.poll_volume();
            LRESULT(0)
        }
        WM_DOWNLOAD_DONE => {
            w.on_downloads();
            LRESULT(0)
        }
        WM_DEVICES_UPDATE => {
            w.on_devices();
            LRESULT(0)
        }
        WM_LIVE_UPDATE => {
            w.on_live();
            LRESULT(0)
        }
        WM_UPDATE_STATE => {
            w.on_update_state();
            LRESULT(0)
        }
        WM_RATES_READY => {
            // The answer to "20 usd to eur" is ready: redraw so the result row updates.
            if w.visible {
                w.paint();
            }
            LRESULT(0)
        }
        WM_DEVICECHANGE => {
            // USB plug/unplug. Returning TRUE (1) tells Windows we accept the change.
            if let Some(ev) = devices::usb_event(wparam.0, lparam.0) {
                w.on_usb_event(ev);
            }
            LRESULT(1)
        }
        WM_BRIGHT_UPDATE => {
            w.on_brightness_update();
            LRESULT(0)
        }
        WM_NCHITTEST => {
            if w.sm.state == NotchState::Hidden {
                LRESULT(HTTRANSPARENT as isize)
            } else {
                LRESULT(HTCLIENT as isize)
            }
        }
        WM_SETCURSOR => {
            let cur = if w.hits.over_interactive() {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            if let Ok(c) = LoadCursorW(None, cur) {
                SetCursor(Some(c));
            }
            LRESULT(1)
        }
        WM_MOUSEACTIVATE => LRESULT(if w.focused_input.is_some() {
            MA_ACTIVATE
        } else {
            MA_NOACTIVATE
        } as isize),
        WM_ACTIVATE
            if (wparam.0 & 0xFFFF) == (WA_INACTIVE as usize) && w.focused_input.is_some() =>
        {
            w.set_smart_focus(None);
            LRESULT(0)
        }
        WM_KILLFOCUS if w.focused_input.is_some() => {
            w.set_smart_focus(None);
            LRESULT(0)
        }
        WM_CAPTURECHANGED if w.drag.is_some() => {
            // Capture lost mid-drag (Win key, Alt+Tab, UAC): end the drag cleanly.
            w.drag = None;
            w.seek_preview = None;
            w.tick();
            w.paint();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !w.tracking_mouse {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
                w.tracking_mouse = true;
            }
            if w.step_aside_if_covering() {
                return LRESULT(0);
            }
            let (px, py) = w.mouse_dip(lparam);
            let (cw, _) = w.canvas_dip();
            w.sm.update_cursor_look(px, cw * 0.5);
            let prev = w.hits.mouse;
            w.hits.mouse = Some((px, py));
            if w.sm.state == NotchState::Expanded && prev != w.hits.mouse {
                w.hits.tip_on = false;
                SetTimer(Some(hwnd), TIMER_TIP_ID, TIP_DELAY_MS, None);
            }
            // Dwell, not drive-by: only a resting pointer opens the island.
            if let Some((ox, oy)) = prev {
                if (px - ox).abs() + (py - oy).abs() > 5.0 {
                    w.sm.restart_hover_dwell();
                }
            }
            // Hover means the pointer is on the island itself, not on the transparent margin of
            // the window around it (or on anything the island overlaps).
            let inside = w.pointer_on_island(px, py);
            if inside != w.sm.hover_active && w.drag.is_none() {
                let cfg = w.cfg.clone();
                w.sm.on_hover_change(inside, &cfg);
            }
            if let Some((kind, id)) = w.drag {
                if let Some(r) = w.slider_ratio(kind, id, px) {
                    w.apply_slider(kind, id, r, false);
                }
            }
            if let Some((t, sx, dragging)) = w.tab_press {
                const MK_LBUTTON_T: usize = 0x0001;
                if wparam.0 & MK_LBUTTON_T == 0 {
                    w.tab_press = None;
                    let _ = ReleaseCapture();
                } else if dragging || (px - sx).abs() > 8.0 {
                    w.tab_press = Some((t, sx, true));
                    w.drag_tab(t, px);
                }
            }
            if let Some((sx, sy, i)) = w.shelf_press {
                const MK_LBUTTON: usize = 0x0001;
                if wparam.0 & MK_LBUTTON == 0 {
                    w.shelf_press = None;
                } else if (px - sx).abs() + (py - sy).abs() > 8.0 {
                    w.shelf_press = None;
                    if let Some(path) = w.shelf.items.get(i).map(|it| it.path.clone()) {
                        // The drag runs a modal loop that dispatches messages to this
                        // window, so release the borrow first.
                        drop(w);
                        crate::os::drop::drag_out(hwnd, &[path]);
                        let _ = PostMessageW(Some(hwnd), WM_ANIM_TICK, WPARAM(1), LPARAM(0));
                        return LRESULT(0);
                    }
                }
            }
            w.tick();
            if prev != w.hits.mouse && (w.sm.state == NotchState::Expanded || w.drag.is_some()) {
                w.paint();
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            w.tracking_mouse = false;
            if w.aside.hold {
                // A leave queued while click-through; `aside_tick` watches the pointer instead.
                return LRESULT(0);
            }
            if w.drag.is_none() {
                w.sm.look_x = 0.0;
                w.hits.mouse = None;
                let cfg = w.cfg.clone();
                w.sm.on_hover_change(false, &cfg);
                w.tick();
                w.paint();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (px, py) = w.mouse_dip(lparam);
            if let Some((r, kind, id)) = w.hits.slider_at(px, py) {
                w.drag = Some((kind, id));
                SetCapture(hwnd);
                let ratio = ((px - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
                w.apply_slider(kind, id, ratio, false);
                w.paint();
            } else if let Some(UiAction::OpenShelfItem(i)) = w.hits.hit_test(px, py) {
                w.shelf_press = Some((px, py, i));
            } else if let (Some(UiAction::SelectTab(t)), true) = (
                w.hits.hit_test(px, py),
                w.hits.header.map(|r| r.contains(px, py)).unwrap_or(false),
            ) {
                if t != ExpandedTab::Settings {
                    w.tab_press = Some((t, px, false));
                    SetCapture(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (px, py) = w.mouse_dip(lparam);
            w.shelf_press = None;
            if let Some((_, _, dragged)) = w.tab_press.take() {
                let _ = ReleaseCapture();
                if dragged {
                    w.cfg.save();
                    w.paint();
                    return LRESULT(0);
                }
            }
            if let Some((kind, id)) = w.drag.take() {
                let _ = ReleaseCapture();
                if let Some(r) = w.slider_ratio(kind, id, px) {
                    w.apply_slider(kind, id, r, true);
                }
                w.seek_preview = None;
                w.tick();
                w.paint();
            } else if let Some(act) = w.hits.hit_test(px, py) {
                w.handle_action(act);
            } else if w.focused_input.is_some() {
                w.set_smart_focus(None);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            w.show_tray_menu();
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            // Middle-click anywhere on the island = play/pause, like a headset button.
            if w.media_snap.has_session {
                w.handle_action(UiAction::MediaTogglePlay);
                w.tick();
                w.paint();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL if matches!(w.sm.state, NotchState::Collapsed | NotchState::Peek) => {
            // Scroll over the island = volume, like a hardware knob.
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            let v = (w.master_vol + delta * 0.02).clamp(0.0, 1.0);
            w.audio.set_master_volume(v);
            w.master_vol = v;
            if v > 0.0 {
                w.master_muted = false;
            }
            w.vol_suppress_until = Instant::now() + Duration::from_millis(600);
            let cfg = w.cfg.clone();
            let muted = w.master_muted;
            w.sm.show_peek(PeekKind::Volume { level: v, muted }, "Volume", "", &cfg);
            w.tick();
            w.paint();
            LRESULT(0)
        }
        WM_MOUSEWHEEL if w.sm.state == NotchState::Expanded => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = ScreenToClient(hwnd, &mut pt);
            let s = w.scale();
            let (px, py) = (pt.x as f32 / s, pt.y as f32 / s);
            let step = if delta > 0 { 1i32 } else { -1 };
            if w.hits.header.map(|r| r.contains(px, py)).unwrap_or(false) {
                let tabs = ExpandedTab::visible_ordered(w.cfg.hidden_tabs, &w.cfg.tab_order);
                let cur = tabs.iter().position(|t| *t == w.sm.active_tab).unwrap_or(0) as i32;
                let next = (cur - step).rem_euclid(tabs.len() as i32) as usize;
                w.handle_action(UiAction::SelectTab(tabs[next]));
            } else if let Some((_, kind, id)) = w
                .hits
                .slider_at(px, py)
                .filter(|(_, k, _)| *k != SLIDER_SEEK)
            {
                let cur = match kind {
                    SLIDER_VOLUME => w.master_vol,
                    SLIDER_BRIGHTNESS => w.bright_state.level,
                    SLIDER_SRC => w.src_vol.map(|v| v.0).unwrap_or(0.5),
                    SLIDER_DC_IN => w.discord.snapshot().input_vol / 100.0,
                    SLIDER_DC_OUT => w.discord.snapshot().output_vol / 200.0,
                    SLIDER_DC_USER => w
                        .discord
                        .snapshot()
                        .users
                        .get(id as usize)
                        .map(|u| u.volume / 200.0)
                        .unwrap_or(0.5),
                    _ => w
                        .app_sessions
                        .iter()
                        .find(|s| s.pid == id)
                        .map(|s| s.volume)
                        .unwrap_or(0.5),
                };
                w.apply_slider(kind, id, cur + step as f32 * 0.04, true);
                w.paint();
            } else if w
                .hits
                .scroll_area2
                .map(|r| r.contains(px, py))
                .unwrap_or(false)
            {
                let max = w.hits.scroll_max2;
                // Clamp first: a stale offset past the end would eat wheel notches.
                let cur = w.scroll2.min(max);
                w.scroll2 = if step > 0 {
                    cur.saturating_sub(1)
                } else {
                    (cur + 1).min(max)
                };
                w.paint();
            } else if w
                .hits
                .scroll_area
                .map(|r| r.contains(px, py))
                .unwrap_or(false)
            {
                let max = w.hits.scroll_max;
                let cur = w.scroll.min(max);
                w.scroll = if step > 0 {
                    cur.saturating_sub(1)
                } else {
                    (cur + 1).min(max)
                };
                w.paint();
            }
            LRESULT(0)
        }
        WM_KEYDOWN if w.focused_input.is_some() => {
            if wparam.0 == VK_ESCAPE.0 as usize {
                if let Some(s) = w.active_input_mut() {
                    s.clear();
                }
                w.set_smart_focus(None);
            } else if wparam.0 == VK_RETURN.0 as usize {
                match w.focused_input {
                    Some(0) => w.handle_action(UiAction::SubmitSearch),
                    Some(1) => w.handle_action(UiAction::AddTask),
                    Some(2) => w.handle_action(UiAction::AddShortcut),
                    _ => w.set_smart_focus(None),
                }
            }
            LRESULT(0)
        }
        WM_CHAR if w.focused_input.is_some() => {
            w.on_char(wparam.0 as u16);
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            let mut paths = Vec::new();
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    DragQueryFileW(hdrop, i, Some(&mut buf));
                    paths.push(String::from_utf16_lossy(&buf[..len as usize]));
                }
            }
            DragFinish(hdrop);
            if w.shelf.add_paths(&paths) > 0 {
                w.select_tab(ExpandedTab::Shelf);
                w.tick();
                w.paint();
            }
            LRESULT(0)
        }
        WM_CLIPBOARDUPDATE => {
            w.clipboard.capture_if_safe(hwnd);
            w.clip_retries = 0;
            w.on_clipboard_image();
            if w.sm.state == NotchState::Expanded && w.sm.active_tab == ExpandedTab::Shelf {
                w.paint();
            }
            LRESULT(0)
        }
        WM_TIMER => {
            match wparam.0 {
                TIMER_CLIP_RETRY_ID => {
                    let _ = KillTimer(Some(hwnd), TIMER_CLIP_RETRY_ID);
                    w.on_clipboard_image();
                }
                TIMER_REPLAY_ID => {
                    let _ = KillTimer(Some(hwnd), TIMER_REPLAY_ID);
                    if MISSED_MEDIA.swap(false, Ordering::Relaxed) {
                        w.handle_media_update();
                    }
                    if MISSED_DOWNLOADS.swap(false, Ordering::Relaxed) {
                        w.on_downloads();
                    }
                    if MISSED_DEVICES.swap(false, Ordering::Relaxed) {
                        w.on_devices();
                    }
                    if MISSED_BRIGHT.swap(false, Ordering::Relaxed) {
                        w.on_brightness_update();
                    }
                    if MISSED_RATES.swap(false, Ordering::Relaxed) && w.visible {
                        w.paint();
                    }
                    if MISSED_LIVE.swap(false, Ordering::Relaxed) {
                        w.on_live();
                    }
                    if MISSED_UPDATE.swap(false, Ordering::Relaxed) {
                        w.on_update_state();
                    }
                    for ev in MISSED_USB.with(|q| std::mem::take(&mut *q.borrow_mut())) {
                        w.on_usb_event(ev);
                    }
                }
                // A queued frame can be lost (e.g. dropped by the borrow guard during a
                // modal menu loop); don't let a stale flag stall the animation.
                TIMER_ANIM_ID
                    if !w.frame_pending
                        || w.frame_posted_at.elapsed() > Duration::from_millis(100) =>
                {
                    w.frame_pending = false;
                    w.tick();
                }
                TIMER_ASIDE_ID => w.aside_tick(),
                TIMER_TIP_ID => {
                    let _ = KillTimer(Some(hwnd), TIMER_TIP_ID);
                    if w.sm.state == NotchState::Expanded && w.hits.mouse.is_some() {
                        w.hits.tip_on = true;
                        w.paint();
                    }
                }
                TIMER_SLOW_ID => w.on_slow_timer(),
                TIMER_FAST_ID => w.on_fast_timer(),
                TIMER_AMBIENT_ID
                    if w.visible
                        && !w.anim_active
                        && (!w.ambient_chain
                            || w.ambient_posted.elapsed() > Duration::from_millis(100)) =>
                {
                    w.ambient_frame()
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            let cfg = w.cfg.clone();
            match wparam.0 as i32 {
                HOTKEY_TOGGLE_HIDE => {
                    w.sm.toggle_manual_hide(&cfg);
                    w.replay_missed();
                    w.tick();
                    w.paint();
                }
                HOTKEY_SEARCH => {
                    if w.sm.manual_hidden {
                        w.sm.toggle_manual_hide(&cfg);
                    }
                    w.select_tab(ExpandedTab::Today);
                    w.tick();
                    w.paint();
                    w.set_smart_focus(Some(0));
                }
                HOTKEY_EXPAND => {
                    if w.sm.manual_hidden {
                        w.sm.toggle_manual_hide(&cfg);
                    }
                    w.handle_action(UiAction::ToggleExpand);
                    if w.sm.state == NotchState::Expanded && !w.sm.hover_active {
                        w.sm.arm_auto_collapse(Duration::from_secs(4));
                    }
                }
                HOTKEY_PREV_TAB | HOTKEY_NEXT_TAB => {
                    if w.sm.manual_hidden {
                        w.sm.toggle_manual_hide(&cfg);
                    }
                    let tabs = ExpandedTab::visible_ordered(cfg.hidden_tabs, &cfg.tab_order);
                    let n = tabs.len().max(1);
                    let cur = if w.sm.state == NotchState::Expanded {
                        tabs.iter().position(|t| *t == w.sm.active_tab).unwrap_or(0)
                    } else {
                        0
                    };
                    let next = if wparam.0 as i32 == HOTKEY_NEXT_TAB { (cur + 1) % n } else { (cur + n - 1) % n };
                    let first_open = w.sm.state != NotchState::Expanded;
                    w.select_tab(tabs[if first_open { cur } else { next }]);
                    if first_open && !w.sm.hover_active {
                        w.sm.arm_auto_collapse(Duration::from_secs(4));
                    }
                    w.tick();
                    w.paint();
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_TRAY => {
            match lparam.0 as u32 {
                WM_RBUTTONUP => w.show_tray_menu(),
                WM_LBUTTONUP => {
                    let cfg = w.cfg.clone();
                    if w.sm.manual_hidden {
                        w.sm.toggle_manual_hide(&cfg);
                    }
                    w.handle_action(UiAction::ToggleExpand);
                    if w.sm.state == NotchState::Expanded {
                        w.sm.arm_auto_collapse(Duration::from_secs(4));
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            match wparam.0 & 0xFFFF {
                IDM_SETTINGS => {
                    w.handle_action(UiAction::SelectTab(ExpandedTab::Settings));
                }
                IDM_TOGGLE => {
                    w.handle_action(UiAction::ToggleExpand);
                    w.sm.arm_auto_collapse(Duration::from_secs(4));
                }
                IDM_HIDE => {
                    let cfg = w.cfg.clone();
                    w.sm.toggle_manual_hide(&cfg);
                    w.replay_missed();
                    w.tick();
                    w.paint();
                }
                IDM_AUTOSTART => {
                    toggle_autostart();
                    w.autostart = is_autostart_enabled();
                }
                IDM_PRIVACY => w.toggle_privacy(),
                IDM_EXIT => {
                    let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            w.dpi = (wparam.0 & 0xFFFF).max(96) as f32;
            w.relayout();
            w.paint();
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            w.relayout();
            w.paint();
            LRESULT(0)
        }
        WM_POWERBROADCAST if wparam.0 == 0xA => {
            // PBT_APMPOWERSTATUSCHANGE: AC plugged / unplugged, battery level step.
            w.poll_system_events();
            w.tick();
            if w.visible {
                w.paint();
            }
            LRESULT(1)
        }
        WM_POWERBROADCAST => {
            // Resume from sleep: re-check fullscreen state and redraw.
            w.check_fullscreen();
            w.paint();
            LRESULT(1)
        }
        WM_PAINT => {
            w.paint();
            let _ = ValidateRect(Some(hwnd), None);
            LRESULT(0)
        }
        WM_CLOSE => {
            // Release the borrow first: DestroyWindow sends WM_DESTROY
            // synchronously, which would otherwise hit the borrow guard and be
            // skipped (no cleanup, no PostQuitMessage, process left running).
            drop(w);
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            w.cleanup();
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
