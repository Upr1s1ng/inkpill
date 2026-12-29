//! Mirrors Windows toast notifications as peeks (opt-in). Reads the Action Center through
//! `UserNotificationListener`. Its change event needs a packaged app, so a small thread polls
//! while the option is on; nothing is stored and nothing leaves the PC. The list in the open island
//! (`History`) lives in memory only.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::core::HSTRING;
use windows::Foundation::Size;
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{NotificationKinds, ToastNotificationManager, ToastNotificationMode, UserNotification};

use crate::modules::spotify::CoverImg;

const POLL: Duration = Duration::from_millis(1500);
const MAX_LEN: usize = 120;
/// Longest text of a notification that is kept.
const MAX_BODY: usize = 300;
/// Most notifications kept in the list.
const KEEP: usize = 60;
/// Logos are read at this size at most (pixels). Windows hands out 150 or more, two thirds of it
/// an empty border, so what is kept is much smaller.
const LOGO: u32 = 160;

/// No `Debug` on purpose: what people write to each other, and login codes, must not end up in a log.
#[derive(Clone, Default)]
pub struct Toast {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
    /// One-time code in the text (see `otp`).
    pub code: Option<String>,
    /// When it came (unix seconds).
    pub at: u64,
    /// It was in the Action Center already when mirroring began: goes on the list without an alert.
    pub old: bool,
}

/// What came in while mirroring was on, newest first. In memory only.
#[derive(Default)]
pub struct History {
    items: Vec<Toast>,
    /// Something came since the list was last open.
    pub unseen: bool,
}

/// A line of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// An app: its newest notification and how many it has.
    App(usize, usize),
    Toast(usize),
}

impl History {
    pub fn add(&mut self, t: Toast) {
        self.items.retain(|o| o.id != t.id);
        let i = self.items.iter().position(|o| o.at <= t.at).unwrap_or(self.items.len());
        self.unseen |= !t.old;
        self.items.insert(i, t);
        self.items.truncate(KEEP);
    }

    pub fn items(&self) -> &[Toast] {
        &self.items
    }

    pub fn get(&self, id: u32) -> Option<&Toast> {
        self.items.iter().find(|t| t.id == id)
    }

    pub fn remove(&mut self, id: u32) {
        self.items.retain(|t| t.id != id);
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.unseen = false;
    }

    /// Grouped by app: the app with the newest notification first.
    pub fn rows(&self) -> Vec<Row> {
        let mut apps: Vec<&str> = Vec::new();
        for t in &self.items {
            if !apps.contains(&t.app.as_str()) {
                apps.push(&t.app);
            }
        }
        let mut rows = Vec::with_capacity(self.items.len() + apps.len());
        for app in apps {
            let of: Vec<usize> = (0..self.items.len()).filter(|i| self.items[*i].app == app).collect();
            rows.push(Row::App(of[0], of.len()));
            rows.extend(of.into_iter().map(Row::Toast));
        }
        rows
    }
}

static LOGOS: Mutex<Option<HashMap<String, Option<Arc<CoverImg>>>>> = Mutex::new(None);

/// The logo of an app that sent something, once it was read.
pub fn logo(aumid: &str) -> Option<Arc<CoverImg>> {
    LOGOS.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(aumid)?.clone()
}

/// Cuts the see-through border off a logo and puts plain white or black ones on a tile, so they
/// can be seen on the dark and on the light island. Pixels are premultiplied BGRA.
fn finish_logo(w: u32, h: u32, px: &[u8]) -> Option<CoverImg> {
    let at = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    };
    let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
    let (mut lum, mut colour, mut solid) = (0.0f64, 0.0f64, 0.0f64);
    for y in 0..h {
        for x in 0..w {
            let p = at(x, y);
            if p[3] > 16 {
                (l, t, r, b) = (l.min(x), t.min(y), r.max(x), b.max(y));
                let (mx, mn) = (p[0].max(p[1]).max(p[2]) as f64, p[0].min(p[1]).min(p[2]) as f64);
                lum += (mx + mn) / 2.0;
                colour += mx - mn;
                solid += p[3] as f64;
            }
        }
    }
    if solid == 0.0 {
        return None;
    }
    let (bw, bh) = (r - l + 1, b - t + 1);
    let side = bw.max(bh);
    let see_through = solid / 255.0 < (bw * bh) as f64 * 0.7;
    let tile: Option<[u8; 3]> = (see_through && colour / solid < 0.12)
        .then_some(lum / solid)
        .and_then(|l| if l > 0.75 { Some([92, 70, 56]) } else if l < 0.3 { Some([246, 240, 236]) } else { None });
    let pad = if tile.is_some() { side / 5 } else { 0 };
    let size = side + 2 * pad;
    let (ox, oy) = (pad + (side - bw) / 2, pad + (side - bh) / 2);
    let mut out = match tile {
        Some([b, g, r]) => [b, g, r, 255].repeat((size * size) as usize),
        None => vec![0; (size * size * 4) as usize],
    };
    for y in 0..bh {
        for x in 0..bw {
            let p = at(l + x, t + y);
            let o = (((y + oy) * size + x + ox) * 4) as usize;
            for k in 0..4 {
                out[o + k] = (p[k] as u32 + out[o + k] as u32 * (255 - p[3] as u32) / 255).min(255) as u8;
            }
        }
    }
    Some(CoverImg { w: size, h: size, bgra: out })
}

fn read_logo(n: &UserNotification) -> Option<CoverImg> {
    let side = 64.0;
    let info = n.AppInfo().ok()?.DisplayInfo().ok()?;
    let stream = info.GetLogo(Size { Width: side, Height: side }).ok()?.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 4 * 1024 * 1024 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let mut bytes = vec![0u8; reader.LoadAsync(size as u32).ok()?.join().ok()? as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    let wic: IWICImagingFactory = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let (w, h, px) = crate::modules::media::decode_image(&wic, &bytes, LOGO)?;
    finish_logo(w, h, &px)
}

/// Reads an app's logo the first time it sends something.
fn fetch_logo(n: &UserNotification, aumid: &str) {
    let known = |m: &Option<HashMap<_, _>>| m.as_ref().is_some_and(|m| m.contains_key(aumid));
    if aumid.is_empty() || known(&LOGOS.lock().unwrap_or_else(|e| e.into_inner())) {
        return;
    }
    put_logo(aumid, read_logo(n));
}

pub fn put_logo(aumid: &str, img: Option<CoverImg>) {
    let mut m = LOGOS.lock().unwrap_or_else(|e| e.into_inner());
    let m = m.get_or_insert_default();
    if m.len() >= 24 {
        m.clear();
    }
    m.insert(aumid.to_string(), img.map(Arc::new));
}

/// Windows 11's Do Not Disturb, also when Windows turned it on by itself for a game or a focus
/// session. Windows 10 and the first Windows 11 releases don't report it, so there it reads as off.
/// (`QUNS_QUIET_TIME` is something else: the first hour after someone's first sign-in.)
pub fn do_not_disturb() -> bool {
    ToastNotificationManager::GetDefault()
        .and_then(|m| m.NotificationMode())
        .is_ok_and(|m| m != ToastNotificationMode::Unrestricted)
}

/// One line, no control characters, capped.
fn tidy(s: &str, max: usize) -> String {
    let one: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let one = one.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > max {
        one.chars().take(max - 1).collect::<String>() + "…"
    } else {
        one
    }
}

/// `list` holds one app name per line (case-insensitive, `#` starts a comment).
pub fn is_muted(list: &str, app: &str) -> bool {
    list.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .any(|l| l.to_lowercase() == app.to_lowercase())
}

fn mute_file() -> std::path::PathBuf {
    crate::config::app_data_dir().join("muted_apps.txt")
}

pub fn mute_app(app: &str) {
    let mut list = std::fs::read_to_string(mute_file()).unwrap_or_default();
    if app.is_empty() || is_muted(&list, app) {
        return;
    }
    if !list.is_empty() && !list.ends_with('\n') {
        list.push('\n');
    }
    list.push_str(app);
    list.push('\n');
    let _ = crate::util::write_atomic(mute_file(), list);
}

fn read(n: &UserNotification) -> windows::core::Result<Toast> {
    let info = n.AppInfo()?;
    let app = info.DisplayInfo()?.DisplayName()?.to_string();
    let binding = n.Notification()?.Visual()?.GetBinding(&HSTRING::from("ToastGeneric"))?;
    let (mut texts, mut raw) = (Vec::new(), String::new());
    for t in binding.GetTextElements()? {
        let t = t.Text()?.to_string();
        texts.push(tidy(&t, MAX_LEN));
        raw += &t;
        raw.push('\n');
    }
    let mut it = texts.into_iter().filter(|t| !t.is_empty());
    let title = it.next().unwrap_or_else(|| app.clone());
    Ok(Toast {
        id: n.Id()?,
        aumid: info.AppUserModelId().map(|s| s.to_string()).unwrap_or_default(),
        title,
        body: tidy(&it.collect::<Vec<_>>().join(" · "), MAX_BODY),
        app: tidy(&app, MAX_LEN),
        code: crate::modules::otp::find_code(&raw),
        // 100 ns steps since 1601.
        at: n.CreationTime().map(|t| (t.UniversalTime / 10_000_000 - 11_644_473_600).max(0) as u64).unwrap_or(0),
        old: false,
    })
}

fn list(l: &UserNotificationListener) -> windows::core::Result<Vec<UserNotification>> {
    Ok(l.GetNotificationsAsync(NotificationKinds::Toast)?.join()?.into_iter().collect())
}

/// Opens the app a toast came from.
pub fn open_app(aumid: &str) -> bool {
    !aumid.is_empty()
        && !aumid.contains(['"', '\n'])
        && crate::modules::command::launch(&format!("shell:AppsFolder\\{aumid}"))
}

/// Removes one toast from the Action Center.
pub fn dismiss(id: u32) {
    std::thread::spawn(move || {
        if let Ok(l) = UserNotificationListener::Current() {
            let _ = l.RemoveNotification(id);
        }
    });
}

pub struct ToastFeed {
    rx: Receiver<Toast>,
    on: Arc<AtomicBool>,
    denied: Arc<AtomicBool>,
    thread: std::thread::Thread,
}

impl ToastFeed {
    pub fn spawn(hwnd: HWND, msg: u32, enabled: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let on = Arc::new(AtomicBool::new(enabled));
        let denied = Arc::new(AtomicBool::new(false));
        let (on2, denied2, raw) = (on.clone(), denied.clone(), hwnd.0 as isize);
        let handle = std::thread::Builder::new()
            .name("inkpill-toasts".into())
            .spawn(move || {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                }
                let mut listener: Option<UserNotificationListener> = None;
                let mut seen: Option<HashSet<u32>> = None;
                loop {
                    if !on2.load(Ordering::Relaxed) {
                        (listener, seen) = (None, None);
                        // Costs nothing while the option is off.
                        std::thread::park();
                        continue;
                    }
                    if listener.is_none() {
                        listener = UserNotificationListener::Current().ok().filter(|l| {
                            l.RequestAccessAsync().and_then(|o| o.join()).ok()
                                == Some(UserNotificationListenerAccessStatus::Allowed)
                        });
                        denied2.store(listener.is_none(), Ordering::Relaxed);
                        if listener.is_none() {
                            crate::log::warn("notification access was not granted");
                            std::thread::park_timeout(Duration::from_secs(60));
                            continue;
                        }
                    }
                    if let Some(Ok(all)) = listener.as_ref().map(list) {
                        let ids: HashSet<u32> = all.iter().filter_map(|n| n.Id().ok()).collect();
                        // Whatever was already in the Action Center when we started is old news.
                        let first = seen.is_none();
                        let old = seen.take().unwrap_or_default();
                        let mut any = false;
                        let mut new = all.iter().filter(|n| n.Id().is_ok_and(|i| !old.contains(&i))).peekable();
                        if new.peek().is_some() {
                            let mute = std::fs::read_to_string(mute_file()).unwrap_or_default();
                            for n in new {
                                if let Ok(t) = read(n) {
                                    if !is_muted(&mute, &t.app) {
                                        fetch_logo(n, &t.aumid);
                                        any |= tx.send(Toast { old: first, ..t }).is_ok();
                                    }
                                }
                            }
                        }
                        if any {
                            unsafe {
                                let _ = PostMessageW(Some(HWND(raw as *mut _)), msg, WPARAM(0), LPARAM(0));
                            }
                        }
                        seen = Some(ids);
                    }
                    std::thread::park_timeout(POLL);
                }
            })
            .expect("spawn toast thread");
        Self { rx, on, denied, thread: handle.thread().clone() }
    }

    pub fn set_enabled(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
        self.thread.unpark();
    }

    pub fn denied(&self) -> bool {
        self.denied.load(Ordering::Relaxed)
    }

    pub fn drain(&self) -> Vec<Toast> {
        self.rx.try_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mute_list_matches_whole_names() {
        let l = "# quiet\nSlack\n  WhatsApp  \n";
        assert!(is_muted(l, "slack"));
        assert!(is_muted(l, "WhatsApp"));
        assert!(!is_muted(l, "Slack Beta"));
        assert!(!is_muted("", "Slack"));
    }

    #[test]
    fn text_is_single_line_and_capped() {
        assert_eq!(tidy("a\r\n b\tc", 9), "a b c");
        assert_eq!(tidy(&"é".repeat(400), MAX_LEN).chars().count(), MAX_LEN);
    }

    fn toast(id: u32, app: &str, at: u64) -> Toast {
        Toast { id, app: app.into(), at, ..Default::default() }
    }

    #[test]
    fn the_list_groups_by_app_newest_first() {
        let mut h = History::default();
        assert!(h.rows().is_empty());
        h.add(Toast { old: true, ..toast(1, "Mail", 10) });
        assert!(!h.unseen, "what was there before is not news");
        for t in [toast(3, "Mail", 30), toast(2, "Chat", 20), toast(4, "Chat", 25)] {
            h.add(t);
        }
        assert!(h.unseen);
        let ids: Vec<u32> = h.items().iter().map(|t| t.id).collect();
        assert_eq!(ids, [3, 4, 2, 1]);
        use Row::{App, Toast as One};
        assert_eq!(h.rows(), [App(0, 2), One(0), One(3), App(1, 2), One(1), One(2)]);
        // The same notification again replaces the old one.
        h.add(toast(1, "Mail", 40));
        assert_eq!((h.items().len(), h.items()[0].id), (4, 1));
        h.remove(3);
        assert!(h.get(3).is_none() && h.get(4).is_some());
        for i in 10..200 {
            h.add(toast(i, "Mail", i as u64));
        }
        assert_eq!((h.items().len(), h.items()[0].id), (KEEP, 199));
        h.clear();
        assert!(h.rows().is_empty() && !h.unseen);
    }

    #[test]
    fn logos_lose_their_border_and_plain_ones_get_a_tile() {
        let draw = |colour: [u8; 4]| {
            let mut px = vec![0u8; 16 * 16 * 4];
            // A ring of 8 x 8 in the middle.
            for y in 4..12 {
                for x in 4..12 {
                    if x == 4 || x == 11 || y == 4 || y == 11 {
                        px[(y * 16 + x) * 4..][..4].copy_from_slice(&colour);
                    }
                }
            }
            px
        };
        let red = finish_logo(16, 16, &draw([0, 0, 255, 255])).unwrap();
        assert_eq!((red.w, red.h, &red.bgra[..4]), (8, 8, &[0u8, 0, 255, 255][..]));
        assert_eq!(red.bgra[(8 + 1) * 4 + 3], 0, "the hole stays see-through");
        for (plain, tile_is_light) in [([255, 255, 255, 255], false), ([0, 0, 0, 255], true)] {
            let l = finish_logo(16, 16, &draw(plain)).unwrap();
            assert_eq!(l.w, 10);
            assert_eq!(l.bgra[3], 255);
            assert_eq!(l.bgra[0] > 128, tile_is_light);
        }
        assert!(finish_logo(4, 4, &[0; 64]).is_none());
    }

    /// `cargo test toast_live -- --ignored --nocapture`: only counts, never prints contents.
    /// With `INKPILL_LOGO_DIR` set it writes the logos there as raw BGRA files.
    #[test]
    #[ignore]
    fn toast_live() {
        let l = UserNotificationListener::Current().expect("listener");
        println!("access: {:?}", l.GetAccessStatus());
        let all = list(&l).expect("list");
        let ok: Vec<Toast> = all.iter().filter_map(|n| read(n).ok()).collect();
        let codes = ok.iter().filter(|t| t.code.is_some()).count();
        println!("{} toasts, {} readable, {codes} with a code", all.len(), ok.len());
        let (mut logos, mut apps) = (0, HashSet::new());
        for n in &all {
            let Some(id) = n.AppInfo().ok().and_then(|i| i.AppUserModelId().ok()) else { continue };
            if !apps.insert(id.to_string()) {
                continue;
            }
            if let Some(l) = read_logo(n) {
                logos += 1;
                if let Ok(dir) = std::env::var("INKPILL_LOGO_DIR") {
                    std::fs::write(format!("{dir}/{logos}_{}x{}.bgra", l.w, l.h), &l.bgra).unwrap();
                }
            }
        }
        println!("{} apps, {logos} with a logo", apps.len());
    }
}
